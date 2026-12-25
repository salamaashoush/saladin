//! What the players fight over. Every seat gets its own of each thing at the
//! same walking cost; whatever is left over lies farther out than that.

use super::climate::Climate;
use super::cover::{Cover, Family, KINDS, Scene};
use super::crew::Crew;
use super::dressing::Stamp;
use super::grid::*;
use super::layout::Layout;
use super::mosaic::Mosaic;
use super::noise::Noise;
use super::parcels::{self, Parcels};
use super::passes::{Flaw, Terrain};
use super::theatre::Dice;
use crate::biomes::{Biome, biome_def};
use crate::fx;
use crate::map::{NodeKind, SiteKind};
use crate::math::Fx;
use crate::rng::hash2_u32;

/// Ground steeper than this will not carry a building.
pub const BUILD_SLOPE: Fx = fx!("0.30");
/// Extra cost of a step, per unit of slope.
const CLIMB: Fx = fx!("2.5");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Landmark {
    /// A level hilltop above a gate, wide enough for a tower and its yard.
    Knoll,
    Harbour,
    Shrine,
    Ruin,
    Spring,
    Lode,
    /// Shoal water far from shore, thick with fish.
    FishingBank,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub cell: usize,
    pub amount: i32,
    pub regen: i32,
}

/// What a site puts on a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Built {
    #[default]
    Open,
    /// A street from a gate to the middle, along which ways to the site are
    /// measured and its roads are found. Built over once they are.
    Street,
    House,
}

fn build_over(built: &mut [Built], kind: SiteKind, at: usize) {
    let r = kind.reach();
    for (dx, dy) in (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|&(dx, dy)| kind.covers(dx, dy)) {
        let i = (at as i32 + dy * SIDE as i32 + dx) as usize;
        built[i] = if dx == 0 || dy == 0 { Built::Street } else { Built::House };
    }
}

/// Where one stands to be at a site: before its four sides, or at a well itself.
pub fn doors(kind: SiteKind, at: usize) -> [usize; 4] {
    let r = if kind.covers(0, 0) { kind.reach() as usize + 1 } else { 0 };
    [at + r, at - r, at + r * SIDE, at - r * SIDE]
}

pub struct Ways {
    /// Cost of each cell for a walker, `SHUT` where he cannot stand.
    pub step: Vec<u32>,
    /// The same, with boats where there is a sea.
    pub sail: Vec<u32>,
}

impl Ways {
    pub fn chart(l: &Layout, t: &Terrain, c: &Climate, cover: &[Cover], road: &[bool], built: &[Built]) -> Ways {
        let step: Vec<u32> = (0..CELLS)
            .map(|i| if t.walkable[i] && in_play(i, 0) && built[i] != Built::House { toll(pace(cover[i], c.slope[i], road[i])) } else { SHUT })
            .collect();
        let sail = if l.plan.isles.is_empty() {
            Vec::new()
        } else {
            (0..CELLS)
                .map(|i| {
                    if l.sea[i] {
                        return if in_play(i, 0) { TILE * 4 / 5 } else { SHUT };
                    }
                    // Boarding a hull takes as long as a short march.
                    let landing = step[i] != SHUT && beside(SIDE, i).any(|j| l.sea[j]);
                    if landing { step[i] + 6 * TILE } else { step[i] }
                })
                .collect()
        };
        Ways { step, sail }
    }

    pub fn between_seats(&self) -> &[u32] {
        if self.sail.is_empty() { &self.step } else { &self.sail }
    }
}

/// Cost of one step on this ground, never below one.
pub fn pace(cover: Cover, slope: Fx, road: bool) -> Fx {
    let ground = if road { Fx::ONE } else { biome_def(cover.biome()).move_cost_mul };
    if ground > 100 {
        return fx!("100");
    }
    (ground * (Fx::ONE + slope * CLIMB)).max(Fx::ONE)
}

pub struct Places {
    pub sites: Vec<(SiteKind, usize)>,
    pub landmarks: Vec<(Landmark, usize)>,
    pub scenes: Vec<(Scene, usize)>,
    pub nodes: Vec<Node>,
    pub soil: Vec<Fx>,
    pub parcels: Parcels,
    pub buildable: Vec<bool>,
}

pub struct Survey<'a> {
    pub crew: Crew,
    pub l: &'a Layout,
    pub t: &'a Terrain,
    pub c: &'a Climate,
    pub seats: &'a [usize],
    pub city: usize,
    /// Walking cost from every seat, and by any means.
    pub walks: Vec<Vec<u32>>,
    pub trips: Vec<Vec<u32>>,
    pub road: &'a [bool],
    pub built: &'a mut Vec<Built>,
}

fn tiles(n: i64) -> u32 {
    n as u32 * TILE
}

/// How far some costs lie apart, in percent of the largest, rounded up.
pub fn spread(costs: impl Iterator<Item = u32>) -> u32 {
    let (lo, hi) = costs.fold((SHUT, 0), |(lo, hi), c| (lo.min(c), hi.max(c)));
    if hi == 0 { 0 } else { (u64::from(hi - lo.min(hi)) * 100).div_ceil(u64::from(hi)) as u32 }
}

impl Survey<'_> {
    fn closest(&self, i: usize) -> u32 {
        self.walks.iter().map(|w| w[i]).min().unwrap_or(SHUT)
    }

    fn hash(&self, i: usize, salt: u32) -> Fx {
        let (x, y) = xy(i);
        Fx::from_num(hash2_u32(x as i32, y as i32, self.l.seed.wrapping_add(salt)) >> 16) / 65536
    }

    /// Room for `reach` cells of building ground each way.
    fn level(&self, buildable: &[bool], i: usize, reach: i32) -> bool {
        (-reach..=reach).all(|dy| (-reach..=reach).all(|dx| buildable[(i as i32 + dy * SIDE as i32 + dx) as usize]))
    }

    /// One place per seat, all at the same walking cost: the first of
    /// `distances` that works for everyone.
    fn one_each(
        &self,
        spots: &[usize],
        taken: &mut Vec<usize>,
        distances: impl Iterator<Item = i64>,
        apart: i32,
        dislike: impl Fn(usize, usize) -> Fx,
    ) -> Option<(Vec<usize>, u32)> {
        // Crowded country may have to stand things a little closer together.
        let tries: Vec<i64> = distances.collect();
        for (d, apart) in [apart, apart * 2 / 3].into_iter().flat_map(|apart| tries.iter().map(move |&d| (d, apart))) {
            let (lo, hi) = (tiles(d) * 97 / 100, tiles(d) * 103 / 100);
            let mut picked: Vec<usize> = Vec::new();
            for (seat, walk) in self.walks.iter().enumerate() {
                let best = spots
                    .iter()
                    .copied()
                    .filter(|&i| (lo..=hi).contains(&walk[i]) && self.closest(i) >= lo)
                    .filter(|&i| taken.iter().chain(&picked).all(|&o| gap2(o, i) >= apart * apart))
                    .min_by_key(|&i| (dislike(seat, i), i));
                match best {
                    Some(i) => picked.push(i),
                    None => break,
                }
            }
            if picked.len() == self.seats.len() {
                taken.extend(&picked);
                // Roads and paint still change the ways: leave a margin.
                return Some((picked, hi * 112 / 100));
            }
        }
        None
    }

    /// Places for everybody to fight over, as many as there are seats, which
    /// taken together favour no one.
    fn between(&self, spots: &[usize], taken: &mut Vec<usize>, least: u32, apart: i32, dislike: impl Fn(usize) -> Fx) -> Vec<usize> {
        let mut lean = Lean(vec![0; self.seats.len()]);
        let mut out = Vec::new();
        for _ in self.seats {
            let found = self.beyond(spots, taken, 1, least, apart, |i| dislike(i) + lean.with(self, i) / 3);
            found.iter().for_each(|&i| lean.add(self, i));
            out.extend(found);
        }
        out
    }

    /// Up to `count` further places, none closer to any seat than `least`.
    fn beyond(&self, spots: &[usize], taken: &mut Vec<usize>, count: usize, least: u32, apart: i32, dislike: impl Fn(usize) -> Fx) -> Vec<usize> {
        let mut out = Vec::new();
        for _ in 0..count {
            let best = spots
                .iter()
                .copied()
                .filter(|&i| self.closest(i) >= least && self.closest(i) != SHUT)
                .filter(|&i| taken.iter().all(|&o| gap2(o, i) >= apart * apart))
                .min_by_key(|&i| (dislike(i), i));
            let Some(i) = best else { break };
            taken.push(i);
            out.push(i);
        }
        out
    }
}

/// Whom the places that belong to nobody lie nearer to, and by how much.
/// Two of a kind that both favour one seat decide a match before it begins.
struct Lean(Vec<u32>);

/// Tiles by which a place is plainly nearer to one seat than to the next.
const CLEAR: i64 = 30;

impl Lean {
    /// Tiles between the most and the least favoured seat, were this one added.
    /// A place exactly between two seats is no fairer: a single bush decides
    /// whose it is. Let it lean, and the next one lean the other way.
    fn with(&self, s: &Survey, i: usize) -> Fx {
        let (seat, by) = Lean::of(s, i);
        let each = self.0.iter().enumerate().map(|(k, v)| if k == seat { v + by } else { *v });
        let (lo, hi) = each.fold((u32::MAX, 0), |(lo, hi), v| (lo.min(v), hi.max(v)));
        Fx::from_num((hi - lo + tiles(CLEAR).saturating_sub(by) * 2) / TILE)
    }

    fn add(&mut self, s: &Survey, i: usize) {
        let (seat, by) = Lean::of(s, i);
        self.0[seat] += by;
    }

    /// The seat it is nearest to, and how much farther the next one goes.
    fn of(s: &Survey, i: usize) -> (usize, u32) {
        let mut d: Vec<(u32, usize)> = s.trips.iter().enumerate().map(|(k, w)| (w[i], k)).collect();
        d.sort_unstable();
        (d[0].1, d.get(1).map_or(0, |next| next.0 - d[0].0))
    }
}

/// Round each Keep nothing grows or lies about: its people camp there.
pub const CAMP: i32 = 8;

pub fn clear_camps(seats: &[usize], t: &Terrain, c: &Climate, cover: &mut [Cover]) {
    for (i, _) in seats.iter().flat_map(|&s| disc(s, CAMP)) {
        let bare = matches!(cover[i].family(), Family::Grass | Family::Field) && cover[i].biome() != Biome::OliveGrove;
        if !bare && t.walkable[i] && !c.stream(i) && !c.wadi(i) {
            cover[i] = Cover::Pasture;
        }
    }
}

/// Open ground from the middle of the City outward, on which it is fought for.
const FIELD: i32 = 14;

/// Settle the city on the most even ground near where the plan put it, and
/// turn everything round it to pasture.
pub fn found_city(l: &Layout, t: &Terrain, c: &Climate, cover: &mut [Cover], trips: &[Vec<u32>], built: &mut [Built]) -> Option<usize> {
    let level: Vec<bool> = (0..CELLS)
        .map(|i| t.walkable[i] && c.slope[i] <= BUILD_SLOPE && !t.ford[i] && !c.stream(i) && !c.wadi(i))
        .collect();
    let (walls, r) = (SiteKind::City, SiteKind::City.reach() + 1);
    let fits = |i: usize| {
        let mut own = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)));
        in_play(i, FIELD as usize)
            && t.passages.iter().all(|p| gap2(p.gate.cell, i) > 14 * 14)
            && own.all(|(dx, dy)| !walls.covers(dx - dx.signum(), dy - dy.signum()) || level[(i as i32 + dy * SIDE as i32 + dx) as usize])
    };
    // A shore may close the field on one side, broken ground hardly.
    let rough = |i: usize| {
        let (mut land, mut water) = (0, 0);
        for (j, _) in disc(i, FIELD).filter(|&(j, _)| !level[j]) {
            *if l.water(j) { &mut water } else { &mut land } += 1;
        }
        (land < 110 && water < 170).then_some(land + water / 3)
    };
    let (at, _) = disc(l.seating.city, 44)
        .filter(|&(i, _)| trips.iter().all(|t| t[i] != SHUT) && fits(i))
        .filter_map(|(i, d2)| Some((i, rough(i)?, d2)))
        .map(|(i, rough, d2)| (i, spread(trips.iter().map(|t| t[i])) * 2 + rough / 6 + d2 as u32 / 90))
        .min_by_key(|&(i, score)| (score, i))?;
    for (i, _) in disc(at, FIELD) {
        if level[i] && !biome_def(cover[i].biome()).buildable {
            cover[i] = Cover::Pasture;
        }
    }
    build_over(built, walls, at);
    Some(at)
}

pub fn buildable(t: &Terrain, c: &Climate, cover: &[Cover]) -> Vec<bool> {
    (0..CELLS)
        .map(|i| t.walkable[i] && in_play(i, 1) && c.slope[i] <= BUILD_SLOPE && biome_def(cover[i].biome()).buildable)
        .collect()
}

pub fn settle(s: &mut Survey, m: &mut Mosaic, dice: &mut Dice) -> Result<Places, Flaw> {
    let (l, t, c) = (s.l, s.t, s.c);
    let players = s.seats.len();
    let mut ground = buildable(t, c, &m.cover);
    let afloat = !s.l.plan.isles.is_empty();
    let clear_of_gates = |i: usize| t.passages.iter().all(|p| gap2(p.gate.cell, i) > 100);
    let spots: Vec<usize> = (0..CELLS)
        .filter(|&i| {
            let (x, y) = xy(i);
            x % 2 == 0 && y % 2 == 0 && in_play(i, 8) && gap2(i, s.city) > (FIELD + 3) * (FIELD + 3) && ground[i] && s.level(&ground, i, 2) && s.closest(i) != SHUT && clear_of_gates(i)
        })
        .collect();

    // Houses never stand on a road that was there before them.
    let yards: Vec<usize> = spots.iter().copied().filter(|&i| disc(i, 2).all(|(j, _)| !s.road[j])).collect();

    let mut taken: Vec<usize> = s.seats.to_vec();
    taken.push(s.city);
    let mut sites = vec![(SiteKind::City, s.city)];
    let mut landmarks = Vec::new();
    let nearest_enemy = (0..players)
        .flat_map(|a| (0..players).filter(move |&b| b != a).map(move |b| (a, b)))
        .map(|(a, b)| s.trips[a][s.seats[b]])
        .min()
        .unwrap_or(SHUT);
    let scale = if afloat { 34 } else { 60.min(i64::from(nearest_enemy / TILE) * 6 / 10) };
    let steps = |from: i64, to: i64| (to.min(from)..=from).rev().step_by(3);
    let near_road = |i: usize| if disc(i, 4).any(|(j, _)| s.road[j]) { Fx::ZERO } else { fx!("0.6") };

    let (villages, edge) = s
        .one_each(&yards, &mut taken, steps(scale, 14), 12, |_, i| s.hash(i, 501) - fertility(l, c, &m.cover, i) * 4)
        .ok_or(Flaw::Unequal(SiteKind::Village))?;
    sites.extend(villages.iter().map(|&i| (SiteKind::Village, i)));
    let shared = |i: usize| {
        // Best between two seats, belonging to neither.
        let mut d: Vec<u32> = s.trips.iter().map(|w| w[i]).collect();
        d.sort_unstable();
        Fx::from_num((d.get(1).copied().unwrap_or(d[0]) - d[0]) / TILE) / 12
    };
    let more = s.between(&yards, &mut taken, edge, 20, |i| s.hash(i, 502) - fertility(l, c, &m.cover, i) * 3);
    sites.extend(more.into_iter().map(|i| (SiteKind::Village, i)));

    let (khans, _) = s
        .one_each(&yards, &mut taken, steps(scale * 11 / 10, 15), 12, |_, i| near_road(i) + s.hash(i, 503) / 2 + shared(i) / 2)
        .ok_or(Flaw::Unequal(SiteKind::Khan))?;
    sites.extend(khans.iter().map(|&i| (SiteKind::Khan, i)));

    for &(kind, at) in &sites[1..] {
        build_over(s.built, kind, at);
    }

    let thirst = |i: usize| (fx!("16") - c.fresh[i]).max(Fx::ZERO) / 8;
    let toward_city = |i: usize| root(gap2(i, s.city)) / 60;
    let (wells, edge) = s
        .one_each(&spots, &mut taken, steps(scale * 7 / 10, 11), 11, |_, i| thirst(i) + toward_city(i) + s.hash(i, 504) / 2)
        .ok_or(Flaw::Unequal(SiteKind::Well))?;
    sites.extend(wells.iter().map(|&i| (SiteKind::Well, i)));
    let more = s.between(&spots, &mut taken, edge, 18, |i| thirst(i) + toward_city(i) + near_road(i) + s.hash(i, 505) / 2);
    sites.extend(more.into_iter().map(|i| (SiteKind::Well, i)));

    let bare = |i: usize| -> Fx {
        let height = (t.z[i] - fx!("1")).clamp(Fx::ZERO, fx!("2")) / 4;
        let rugged = if disc(i, 6).any(|(j, _)| c.slope[j] > fx!("0.4")) { fx!("0.5") } else { Fx::ZERO };
        fx!("1") - height - rugged
    };
    let (lodes, edge) = s
        .one_each(&spots, &mut taken, steps(scale * 9 / 10, 13), 11, |_, i| bare(i) + s.hash(i, 506) / 2)
        .ok_or(Flaw::NoLode)?;
    let more = s.beyond(&spots, &mut taken, 2 + players / 3, edge, 26, |i| bare(i) + shared(i) + s.hash(i, 507) / 2);
    let lodes: Vec<usize> = lodes.into_iter().chain(more).collect();
    landmarks.extend(lodes.iter().map(|&i| (Landmark::Lode, i)));

    for p in &t.passages {
        if let Some(k) = p.knoll
            && s.level(&ground, k, 1)
        {
            landmarks.push((Landmark::Knoll, k));
            taken.push(k);
        }
    }
    harbours(s, &spots, &mut taken, &mut landmarks);
    let above = |i: usize| fx!("2") - (t.z[i] - c.above[i].min(t.z[i])).min(fx!("1")) - t.z[i].min(fx!("4")) / 4;
    let shrines = s.beyond(&spots, &mut taken, 2, tiles(18), 26, |i| above(i) + s.hash(i, 508));
    landmarks.extend(shrines.into_iter().map(|i| (Landmark::Shrine, i)));
    let ruins = s.beyond(&spots, &mut taken, 3, tiles(24), 28, |i| s.hash(i, 509));
    landmarks.extend(ruins.into_iter().map(|i| (Landmark::Ruin, i)));
    let parched: Vec<usize> = spots.iter().copied().filter(|&i| c.rain[i] < fx!("0.24") && c.fresh[i] > 18).collect();
    if parched.len() > 400 {
        let springs = s.beyond(&parched, &mut taken, 3, tiles(16), 30, |i| s.hash(i, 510));
        landmarks.extend(springs.into_iter().map(|i| (Landmark::Spring, i)));
    }

    gather_fields(s, m, &sites);
    let plain = m.cover.clone();
    let scenes = dress(s, m, &spots, &mut taken, &sites, &landmarks, dice);
    // A scene keeps the crops it was drawn with.
    let kept: Vec<bool> = m.cover.iter().zip(&plain).map(|(now, then)| now != then).collect();
    let parcels = parcels::divide(s.crew, l.seed, c, m, s.road, &kept);
    clear_camps(s.seats, t, c, &mut m.cover);
    ground = buildable(t, c, &m.cover);
    // Paint can narrow the building ground, never under a site.
    for i in taken.iter().take(players).chain(sites.iter().map(|(_, i)| i)) {
        if !s.level(&ground, *i, 1) {
            return Err(Flaw::Undermined);
        }
    }
    // The paint also changes how fast the ground is crossed.
    for (free, built) in ground.iter_mut().zip(s.built.iter()) {
        *free &= *built == Built::Open;
    }
    let step = Ways::chart(l, t, c, &m.cover, s.road, s.built).step;
    s.walks = s.crew.map(s.seats, |&seat| walk(SIDE, &step, &[seat], None).cost);
    let soil = share_soil(s, &m.cover, &ground);
    let nodes = stock(s, m, &sites, &mut landmarks, &lodes, nearest_enemy, afloat)?;
    Ok(Places { sites, landmarks, scenes, nodes, soil, parcels, buildable: ground })
}

/// Ploughland lies round the places people live and along the river flats;
/// the rest of the country goes back to grass and scrub.
fn gather_fields(s: &Survey, m: &mut Mosaic, sites: &[(SiteKind, usize)]) {
    let (l, c) = (s.l, s.c);
    let ragged = Noise::new(fx!("0.06"), l.seed.wrapping_add(520), 3);
    let marks = |cells: &mut dyn Iterator<Item = usize>| {
        let mut on = vec![false; CELLS];
        cells.for_each(|i| on[i] = true);
        distance(s.crew, &on)
    };
    let homes = marks(&mut s.seats.iter().copied());
    let villages = marks(&mut sites.iter().filter(|x| matches!(x.0, SiteKind::Village | SiteKind::City)).map(|x| x.1));
    // Past the border there are villages nobody has counted.
    let beyond = marks(&mut (0..CELLS).filter(|&i| {
        let (x, y) = xy(i);
        !in_play(i, 0) && x % 28 == 9 && y % 28 == 9 && c.slope[i] < fx!("0.1") && !l.water(i)
    }));
    let painted = s.crew.grid(SIDE, |x, y| {
        let (i, now) = (y * SIDE + x, m.cover[y * SIDE + x]);
        let wander = ragged.at(spot(x, y)) * 9;
        let rain = c.rain[i];
        let near = (villages.at(i) - fx!("15")).min(homes.at(i) - fx!("13")).min(beyond.at(i) - fx!("11")) + wander;
        let arable = c.slope[i] < fx!("0.2") && (rain > fx!("0.17") || c.fresh[i] < 12);
        let tilled = arable && (near < Fx::ZERO || (c.floodplain[i] && wander > fx!("-1.5")));
        let next = match now.family() {
            Family::Field if !tilled => {
                if rain > fx!("0.42") { Cover::Meadow } else if rain > fx!("0.30") { Cover::Pasture } else { Cover::Steppe }
            }
            Family::Grass | Family::Clay if tilled && s.t.walkable[i] => {
                if rain > fx!("0.27") || c.fresh[i] < 12 { Cover::Wheat } else { Cover::Stubble }
            }
            _ => now,
        };
        (next, near < 8 || c.floodplain[i])
    });
    m.cover = painted.iter().map(|p| p.0).collect();
    m.settled = painted.iter().map(|p| p.1).collect();
}

fn harbours(s: &Survey, spots: &[usize], taken: &mut Vec<usize>, out: &mut Vec<(Landmark, usize)>) {
    if !s.l.plan.has_sea() {
        return;
    }
    // A bay has land on three sides of its water.
    let sheltered = |i: usize| {
        let (mut wet, mut all) = (0, 0);
        for (j, _) in disc(i, 8) {
            all += 1;
            wet += i32::from(s.l.sea[j]);
        }
        (Fx::from_num(wet) / all - fx!("0.27")).abs() * 6
    };
    let quays: Vec<usize> = spots.iter().copied().filter(|&i| s.l.shore[i] < 5).collect();
    let ranked: std::collections::BTreeMap<usize, Fx> = quays.iter().map(|&i| (i, sheltered(i) + s.hash(i, 511) / 3)).collect();
    let count = if s.l.plan.isles.is_empty() { 3 } else { s.l.plan.isles.len().clamp(3, 8) };
    let found = s.beyond(&quays, taken, count, tiles(9), 24, |i| ranked[&i]);
    out.extend(found.into_iter().map(|i| (Landmark::Harbour, i)));
}

/// How well land grows by nature, before the seats are evened out.
fn fertility(l: &Layout, c: &Climate, cover: &[Cover], i: usize) -> Fx {
    if l.water(i) {
        return Fx::ZERO;
    }
    let by_cover = match cover[i].family() {
        Family::Field => fx!("0.12"),
        Family::Grass | Family::Wood => fx!("0.04"),
        Family::Marsh => fx!("0.02"),
        Family::Scrub | Family::Lava | Family::Alpine => fx!("-0.04"),
        Family::Water | Family::Sand | Family::Gravel | Family::Clay => fx!("-0.12"),
        Family::Rock | Family::Snow | Family::Salt => fx!("-0.4"),
    };
    let silt = if c.floodplain[i] { fx!("0.14") } else { Fx::ZERO };
    let damp = if c.damp[i] { fx!("0.08") } else { Fx::ZERO };
    (fx!("0.10") + c.rain[i] * fx!("0.42") + silt + damp + by_cover - c.slope[i] * fx!("0.9")).clamp(Fx::ZERO, fx!("0.72"))
}

/// Give every seat the same spread of soils: the best ground of each home takes
/// the same values in the same order.
fn share_soil(s: &Survey, cover: &[Cover], ground: &[bool]) -> Vec<Fx> {
    const HOME: i64 = 30;
    let mut soil = s.crew.grid(SIDE, |x, y| fertility(s.l, s.c, cover, y * SIDE + x));
    let homes: Vec<Vec<usize>> = s
        .walks
        .iter()
        .map(|walk| {
            let mut own: Vec<usize> =
                (0..CELLS).filter(|&i| ground[i] && walk[i] <= tiles(HOME) && walk[i] == s.closest(i)).collect();
            own.sort_by_key(|&i| (std::cmp::Reverse(soil[i]), i));
            own
        })
        .collect();
    let common = homes.iter().map(Vec::len).min().unwrap_or(0).max(1);
    for own in homes {
        for (rank, i) in own.into_iter().enumerate() {
            let t = Fx::from_num(rank as i64) / common as i64;
            soil[i] = if t < 1 { fx!("0.62") - t * fx!("0.44") } else { fx!("0.17") };
        }
    }
    soil
}

fn dress(s: &Survey, m: &mut Mosaic, spots: &[usize], taken: &mut Vec<usize>, sites: &[(SiteKind, usize)], landmarks: &[(Landmark, usize)], dice: &mut Dice) -> Vec<(Scene, usize)> {
    let (l, t, c) = (s.l, s.t, s.c);
    let mut free: Vec<bool> = (0..CELLS)
        .map(|i| {
            t.walkable[i]
                && !l.water(i)
                && !c.stream(i)
                && !c.wadi(i)
                && c.slope[i] < fx!("0.4")
        })
        .collect();
    for (at, reach) in s.seats.iter().map(|&at| (at, CAMP)).chain(sites.iter().map(|&(kind, at)| (at, kind.reach() + 3))) {
        disc(at, reach).for_each(|(i, _)| free[i] = false);
    }
    let mut scenes: Vec<(Scene, usize)> = Vec::new();
    let marks: Vec<(Scene, usize)> = landmarks
        .iter()
        .filter_map(|&(mark, at)| {
            let scene = match mark {
                Landmark::Spring => Scene::Oasis,
                Landmark::Shrine => Scene::Chapel,
                Landmark::Ruin => Scene::RuinedFort,
                Landmark::Lode => Scene::Quarry,
                Landmark::Knoll | Landmark::Harbour | Landmark::FishingBank => return None,
            };
            Some((scene, at))
        })
        .collect();
    let mut stamp = Stamp { cover: &mut m.cover, z: &t.z, climate: c, free: &free };
    for (k, &(scene, at)) in marks.iter().enumerate() {
        stamp.press(at, scene, l.seed.wrapping_add(600 + k as u32));
    }

    // The same five scenes lie within a short walk of every seat.
    let home = [Scene::Mill, Scene::Fold, Scene::Copse, Scene::Quarry, Scene::Orchard];
    for (seat, walk) in s.walks.iter().enumerate() {
        for (k, scene) in home.into_iter().enumerate() {
            let at = spots
                .iter()
                .copied()
                .filter(|&i| (tiles(17)..tiles(44)).contains(&walk[i]) && taken.iter().all(|&o| gap2(o, i) > 110))
                .min_by_key(|&i| (s.hash(i, 520 + (seat * 8 + k) as u32), i));
            if let Some(at) = at {
                taken.push(at);
                stamp.press(at, scene, l.seed.wrapping_add(700 + (seat * 8 + k) as u32));
                scenes.push((scene, at));
            }
        }
    }
    let mut rest: Vec<usize> = spots.iter().copied().filter(|&i| t.z[i] < l.plan.crest * fx!("0.8")).collect();
    dice.shuffle(&mut rest);
    let mut used: std::collections::BTreeMap<Scene, i64> = Default::default();
    for at in rest {
        if taken.iter().any(|&o| gap2(o, at) < 121) || scenes.iter().any(|&(_, o)| gap2(o, at) < 30 * 30) {
            continue;
        }
        let kind = match () {
            () if l.regions.iter().any(|r| r.share[at] > fx!("0.5") && r.country == super::theatre::Country::LavaField) => super::cover::LAVA,
            () if l.regions.iter().any(|r| r.share[at] > fx!("0.5") && r.country == super::theatre::Country::SandSea) => super::cover::DUNES,
            () => m.kinds[m.province[at] as usize],
        };
        let pick = KINDS[kind]
            .scenes
            .iter()
            .copied()
            .filter(|scene| match scene {
                Scene::Cove | Scene::SaltPan => l.shore[at] < 9,
                Scene::Quarry | Scene::Mesa => disc(at, 7).any(|(j, _)| c.slope[j] > fx!("0.35")),
                Scene::Causeway => l.lake.contains(&true),
                Scene::Tell | Scene::Mill | Scene::Orchard | Scene::Press | Scene::Terrace | Scene::WheatRing => m.settled[at],
                _ => true,
            })
            .filter(|scene| used.get(scene).copied().unwrap_or(0) < cap(*scene))
            .min_by_key(|scene| (Fx::from_num(used.get(scene).copied().unwrap_or(0)) + dice.up_to(fx!("0.9")), *scene));
        if let Some(scene) = pick {
            *used.entry(scene).or_default() += 1;
            stamp.press(at, scene, l.seed.wrapping_add(900 + scenes.len() as u32));
            scenes.push((scene, at));
        }
    }
    scenes
}

fn cap(scene: Scene) -> i64 {
    match scene {
        Scene::Pan | Scene::SaltPan | Scene::Crater => 4,
        Scene::RuinedFort | Scene::Mesa => 6,
        Scene::Cistern => 9,
        _ => 99,
    }
}

struct Quota {
    kind: NodeKind,
    count: usize,
    /// Nodes that stand together.
    clump: usize,
    /// Walking band, in tiles.
    band: (i64, i64),
}

const fn quota(kind: NodeKind, count: usize, clump: usize, band: (i64, i64)) -> Quota {
    Quota { kind, count, clump, band }
}

/// What lies about every seat, to the last tree.
const HOME: [Quota; 10] = [
    quota(NodeKind::Stone, 4, 4, (9, 20)),
    quota(NodeKind::Herd, 4, 4, (9, 20)),
    quota(NodeKind::Timber, 12, 6, (9, 21)),
    quota(NodeKind::Iron, 3, 3, (15, 34)),
    quota(NodeKind::Pitch, 2, 2, (15, 34)),
    quota(NodeKind::Gold, 2, 2, (20, 38)),
    quota(NodeKind::Stone, 4, 4, (22, 42)),
    quota(NodeKind::Herd, 4, 4, (22, 42)),
    quota(NodeKind::Timber, 21, 7, (22, 42)),
    quota(NodeKind::Timber, 20, 10, (26, 44)),
];

pub fn worth(kind: NodeKind) -> i32 {
    match kind {
        NodeKind::Timber | NodeKind::Fish => 120,
        NodeKind::Gold => 140,
        NodeKind::Herd => 160,
        NodeKind::Stone | NodeKind::Iron | NodeKind::Pitch => 200,
    }
}

fn unsuited(s: &Survey, cover: &[Cover], kind: NodeKind, i: usize) -> Fx {
    let family = cover[i].family();
    let rocky = || disc(i, 3).any(|(j, _)| cover[j].family() == Family::Rock);
    let bad = match kind {
        NodeKind::Timber => match family {
            Family::Wood => 0,
            Family::Scrub => 2,
            Family::Grass => 3,
            _ => 4,
        },
        NodeKind::Stone | NodeKind::Iron => match family {
            Family::Rock => 0,
            _ if rocky() => 1,
            Family::Gravel | Family::Lava => 2,
            Family::Field => 5,
            _ => 3,
        },
        NodeKind::Gold => if rocky() { 0 } else { 2 },
        NodeKind::Herd => match family {
            Family::Grass => 0,
            Family::Alpine | Family::Scrub => 1,
            _ => 3,
        },
        NodeKind::Pitch => match family {
            Family::Clay | Family::Salt | Family::Lava | Family::Gravel => 0,
            Family::Grass | Family::Scrub => 2,
            _ => 3,
        },
        NodeKind::Fish => 0,
    };
    Fx::from_num(bad) / 2 + s.hash(i, 540 + kind as u32) * fx!("0.8")
}

struct Shelf {
    nodes: Vec<Node>,
    /// Cells a node may still take.
    open: Vec<bool>,
}

impl Shelf {
    fn put(&mut self, kind: NodeKind, cell: usize, amount: i32, regen: i32) {
        self.nodes.push(Node { kind, cell, amount, regen });
        for (j, _) in disc(cell, 1) {
            self.open[j] = false;
        }
    }

    /// Up to `count` cells of `from`, in clumps round the best of them.
    fn clumps(&self, mut from: Vec<(Fx, usize)>, count: usize, clump: usize) -> Vec<usize> {
        from.sort_unstable();
        let mut out: Vec<usize> = Vec::new();
        while out.len() < count {
            let fits = |i: usize, out: &[usize]| self.open[i] && out.iter().all(|&o| gap2(o, i) > 2);
            let Some(&(_, anchor)) = from.iter().find(|(_, i)| fits(*i, &out)) else { break };
            let mut around: Vec<(i32, usize)> = from.iter().map(|&(_, i)| (gap2(anchor, i), i)).filter(|(d, _)| *d <= 36).collect();
            around.sort_unstable();
            let want = (out.len() + clump).min(count);
            for (_, i) in around {
                if out.len() >= want {
                    break;
                }
                if fits(i, &out) {
                    out.push(i);
                }
            }
        }
        out
    }
}

fn stock(
    s: &Survey,
    m: &Mosaic,
    sites: &[(SiteKind, usize)],
    landmarks: &mut Vec<(Landmark, usize)>,
    lodes: &[usize],
    nearest_enemy: u32,
    afloat: bool,
) -> Result<Vec<Node>, Flaw> {
    let (l, t, c) = (s.l, s.t, s.c);
    let mut open: Vec<bool> = (0..CELLS)
        .map(|i| t.walkable[i] && in_play(i, 2) && !s.road[i] && !c.stream(i) && s.closest(i) != SHUT && c.slope[i] < fx!("0.42"))
        .collect();
    for p in &t.passages {
        disc(p.gate.cell, 7).for_each(|(j, _)| open[j] = false);
    }
    for &seat in s.seats {
        disc(seat, CAMP).for_each(|(j, _)| open[j] = false);
    }
    for &(kind, at) in sites.iter() {
        disc(at, if kind == SiteKind::City { FIELD } else { 4 }).for_each(|(j, _)| open[j] = false);
    }
    for &(mark, at) in landmarks.iter().filter(|(mark, _)| *mark != Landmark::Lode) {
        disc(at, if mark == Landmark::Knoll { 3 } else { 2 }).for_each(|(j, _)| open[j] = false);
    }
    let mut shelf = Shelf { nodes: Vec::new(), open };

    // Homes shrink together when the seats are close, so none overlap.
    let home = (nearest_enemy.min(tiles(100)) * 47 / 100).clamp(tiles(24), tiles(45));
    let shrink = |d: i64| (u64::from(tiles(d)) * u64::from(home) / u64::from(tiles(45))) as u32;
    for q in &HOME {
        for walk in &s.walks {
            let mut found = Vec::new();
            for ease in [10u32, 13, 16, 20] {
                let (lo, hi) = (shrink(q.band.0) * 10 / ease, shrink(q.band.1) * ease / 10);
                let from: Vec<(Fx, usize)> = (0..CELLS)
                    // A lode is a prize of its own, not part of the home.
                    .filter(|&i| q.kind != NodeKind::Iron || lodes.iter().all(|&o| gap2(o, i) > 200))
                    .filter(|&i| shelf.open[i] && (lo..=hi).contains(&walk[i]) && walk[i] == s.closest(i))
                    .map(|i| (unsuited(s, &m.cover, q.kind, i), i))
                    .collect();
                found = shelf.clumps(from, q.count, q.clump);
                if found.len() == q.count {
                    break;
                }
            }
            if found.len() < q.count {
                return Err(Flaw::Short(q.kind));
            }
            for i in found {
                shelf.put(q.kind, i, worth(q.kind), 0);
            }
        }
    }
    let ring = home.max(tiles(45)) + tiles(2);
    for (k, &at) in lodes.iter().enumerate() {
        let own = k < s.seats.len();
        for (kind, count) in [(NodeKind::Gold, if own { 4 } else { 6 }), (NodeKind::Iron, 2)] {
            let from: Vec<(Fx, usize)> = disc(at, 7).filter(|&(i, _)| shelf.open[i]).map(|(i, d)| (Fx::from_num(d), i)).collect();
            let found = shelf.clumps(from, count, count);
            if own && found.len() < count {
                return Err(Flaw::NoLode);
            }
            for i in found {
                shelf.put(kind, i, worth(kind) * if own { 1 } else { 2 }, 0);
            }
        }
    }
    wild(s, m, &mut shelf, ring);
    fisheries(s, &m.cover, &mut shelf, landmarks, ring, afloat, l)?;
    Ok(shelf.nodes)
}

/// Everything beyond the homes grows where the ground suits it.
fn wild(s: &Survey, m: &Mosaic, shelf: &mut Shelf, ring: u32) {
    for i in 0..CELLS {
        if !shelf.open[i] || s.closest(i) <= ring {
            continue;
        }
        let (x, y) = xy(i);
        let herd = |salt: u32| hash2_u32((x / 11) as i32, (y / 11) as i32, s.l.seed.wrapping_add(salt)) % 100;
        let (kind, per_mille) = match m.cover[i].family() {
            Family::Wood => (NodeKind::Timber, 140),
            Family::Rock if herd(1) < 22 => (NodeKind::Iron, 60),
            Family::Rock => (NodeKind::Stone, 45),
            Family::Grass if herd(2) < 9 => (NodeKind::Herd, 60),
            Family::Clay | Family::Lava | Family::Salt if herd(3) < 10 => (NodeKind::Pitch, 50),
            Family::Gravel if herd(4) < 14 => (NodeKind::Stone, 50),
            Family::Scrub => (NodeKind::Timber, 14),
            _ => continue,
        };
        if s.hash(i, 560) * 1000 < per_mille {
            shelf.put(kind, i, worth(kind), 0);
        }
    }
}

fn fisheries(s: &Survey, cover: &[Cover], shelf: &mut Shelf, landmarks: &mut Vec<(Landmark, usize)>, ring: u32, afloat: bool, l: &Layout) -> Result<(), Flaw> {
    let lone = |i: usize, nodes: &[Node], apart: i32| nodes.iter().filter(|n| n.kind == NodeKind::Fish).all(|n| gap2(n.cell, i) >= apart * apart);
    if afloat {
        // Every home gets as many shoals as the poorest waters hold.
        const SHOALS: usize = 5;
        let mut own: Vec<Vec<usize>> = Vec::new();
        let mut shoals: Vec<usize> = Vec::new();
        for trip in &s.trips {
            let mut near: Vec<(Fx, usize)> = (0..CELLS)
                .filter(|&i| l.sea[i] && in_play(i, 4) && (tiles(18)..tiles(78)).contains(&trip[i]))
                .filter(|&i| s.trips.iter().all(|o| o[i] >= trip[i]))
                // The nearest waters first, a little shuffled.
                .map(|i| (Fx::from_num(trip[i] / TILE / 14) + s.hash(i, 570), i))
                .collect();
            near.sort_unstable();
            let mut found = Vec::new();
            for (_, i) in near {
                if found.len() < SHOALS && shoals.iter().all(|&o| gap2(o, i) >= 25) {
                    found.push(i);
                    shoals.push(i);
                }
            }
            own.push(found);
        }
        let common = own.iter().map(Vec::len).min().unwrap_or(0);
        if common < 3 {
            return Err(Flaw::Short(NodeKind::Fish));
        }
        for i in own.iter().flat_map(|o| &o[..common]) {
            shelf.nodes.push(Node { kind: NodeKind::Fish, cell: *i, amount: 120, regen: 1 });
        }
    }
    // Lakes and open sea hold more, but never inside anyone's home.
    let dry: Vec<bool> = (0..CELLS).map(|i| !l.sea[i] && !(l.lake[i] && !l.salt[i])).collect();
    let deep = distance(s.crew, &dry);
    let homely: Vec<bool> = (0..CELLS).map(|i| s.closest(i) <= ring).collect();
    let from_home = distance(s.crew, &homely);
    let mut open: Vec<(Fx, usize)> = (0..CELLS)
        .filter(|&i| !dry[i] && in_play(i, 4) && deep.squared[i] >= 2 && from_home.squared[i] > 36)
        .map(|i| (s.hash(i, 571) + if cover[i] == Cover::Reef { Fx::ZERO } else { Fx::ONE }, i))
        .collect();
    open.sort_unstable();
    let mut banks = 0;
    for (_, i) in open {
        let offshore = l.sea[i] && deep.squared[i] >= 13 * 13;
        if offshore && banks < 7 && lone(i, &shelf.nodes, 34) && s.trips.iter().all(|t| t[i] == SHUT || t[i] > tiles(56)) {
            banks += 1;
            landmarks.push((Landmark::FishingBank, i));
            for (j, _) in disc(i, 3).filter(|(_, d)| matches!(d, 0 | 9)) {
                shelf.nodes.push(Node { kind: NodeKind::Fish, cell: j, amount: 300, regen: 2 });
            }
        } else if !offshore && lone(i, &shelf.nodes, 13) {
            shelf.nodes.push(Node { kind: NodeKind::Fish, cell: i, amount: 120, regen: 1 });
        }
    }
    Ok(())
}
