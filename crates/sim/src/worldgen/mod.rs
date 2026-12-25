//! Lays the ground for one match: a drawn plan, solved for its players on a
//! graph, raised by erosion, gated, watered, planted and settled. Pure fixed
//! point; the same spec gives the same ground on every machine and for any
//! number of threads.
//!
//! Each stage may turn a map down, the cheap ones first. The next attempt then
//! starts from a fresh plan.

mod brooks;
mod climate;
mod cover;
mod crew;
mod dressing;
mod erosion;
mod grid;
mod landscape;
mod layout;
mod line;
mod mosaic;
mod noise;
mod parcels;
mod passes;
mod places;
mod pools;
mod relief;
mod roads;
mod seating;
mod theatre;

pub use brooks::{Bed, ChannelKind, Reach, ReachEnd, ReachPoint};
pub use cover::{Cover, Family, Scene};
pub use landscape::{CLIMATES, LAYERS, Landscape, Layer, Track};
pub use parcels::Parcel;
pub use passes::Flaw;
pub use places::Landmark;

pub(crate) use grid::{APRON, PLAY, SIDE, tile_index};
pub(crate) use landscape::tile_of;

use crate::biomes::biome_def;
use crate::map::{Crossing, GateKind, MapSpec, NodeSeed, Province, Seat, SiteSeed, Tile};
use crate::math::{Fx, Fnv1a};
use crate::rng::Rng;
use climate::Climate;
use crew::Crew;
use grid::*;
use layout::{Layout, lay};
use passes::Terrain;
use places::{Built, Places, Survey, Ways, spread};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use theatre::{Dice, On, Opening};

pub const MOST_PLAYERS: usize = 8;
const ATTEMPTS: usize = 400;

/// Finished ground in playable tiles, plus the fields that reach past them.
pub struct World {
    pub landscape: Landscape,
    pub walkable: Vec<bool>,
    pub buildable: Vec<bool>,
    pub province: Vec<u16>,
    pub cliffs: Vec<bool>,
    pub lie: Vec<Lie>,
    pub seats: Vec<Seat>,
    pub sites: Vec<SiteSeed>,
    pub nodes: Vec<NodeSeed>,
    pub provinces: Vec<Province>,
    pub crossings: Vec<Crossing>,
    pub borders: Vec<(u16, u16)>,
    pub roads: Vec<Vec<Tile>>,
    pub rivers: Vec<Vec<Tile>>,
}

pub use cover::Lie;

/// Cost of walking onto ground of this cover, never below one.
pub use places::pace;

/// `threads` changes how long this takes and nothing else.
pub fn build(spec: MapSpec, threads: Option<usize>) -> World {
    let crew = threads.map_or_else(Crew::every_core, Crew::new);
    let players = usize::from(spec.players).clamp(1, MOST_PLAYERS);
    let mut h = Fnv1a::default();
    h.write_u64(spec.seed);
    h.write_u64(u64::from(spec.theatre as u8) << 8 | players as u64);
    // Later plans are begun before the earlier ones are judged. The earliest
    // sound one wins, so the choice does not depend on how many run at once.
    let abreast = crew.hands().div_ceil(2);
    let (next, first_sound) = (AtomicUsize::new(0), AtomicUsize::new(usize::MAX));
    let work = |_: &usize| {
        let mut tried: Vec<(usize, Result<World, Flaw>)> = Vec::new();
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let beaten = || first_sound.load(Ordering::Relaxed) < n;
            if n >= ATTEMPTS || beaten() {
                return tried;
            }
            let mut h = h;
            h.write_u64(n as u64);
            let world = attempt(crew.split(abreast), spec, players, (h.0 ^ (h.0 >> 32)) as u32, &beaten);
            if world.is_ok() {
                first_sound.fetch_min(n, Ordering::Relaxed);
            }
            tried.push((n, world));
        }
    };
    let hands: Vec<usize> = (0..abreast).collect();
    let mut tried: Vec<_> = Crew::new(abreast).map(&hands, work).into_iter().flatten().collect();
    tried.sort_by_key(|t| t.0);
    let mut rejected: Vec<Flaw> = Vec::new();
    for (_, world) in tried {
        match world {
            Ok(mut world) => {
                world.landscape.rejected = rejected;
                return world;
            }
            Err(flaw) => rejected.push(flaw),
        }
    }
    panic!("no playable ground in {ATTEMPTS} plans for {spec:?}: {rejected:?}")
}

/// `beaten` says when an earlier plan has won and this one can be dropped.
fn attempt(crew: Crew, spec: MapSpec, players: usize, seed: u32, beaten: &dyn Fn() -> bool) -> Result<World, Flaw> {
    let go_on = || if beaten() { Err(Flaw::Beaten) } else { Ok(()) };
    let mut dice = Dice(Rng::new(seed));
    let plan = theatre::draw(spec.theatre, players, &mut dice);
    let mut l = lay(crew, plan, players, seed, &mut dice).ok_or(Flaw::Unseatable)?;
    if !shares_evenly(&l) {
        return Err(Flaw::Uneven);
    }
    let mut relief = relief::raise(crew, &l, &mut dice);
    let town = std::mem::take(&mut relief.town);
    pools::dig(&mut l, &mut relief.z)?;
    let l = l;
    go_on()?;
    let mut t = passes::open_and_seal(crew, &l, relief, &town)?;
    go_on()?;
    let c = climate::weather(crew, &l, &mut t, &town);
    let mut m = mosaic::cover(crew, &l, &t, &c, &mut dice);

    let mut seats = l.seating.seats.clone();
    let from = |seats: &[usize], step: &[u32]| crew.map(seats, |&s| walk(SIDE, step, &[s], None).cost);
    for &seat in &seats {
        for (i, d2) in disc(seat, 12) {
            let channel = c.stream(i) || c.wadi(i);
            if t.walkable[i] && (d2 <= 36 || !channel) && !biome_def(m.cover[i].biome()).buildable {
                m.cover[i] = Cover::Pasture;
            }
        }
        pools::clear_landing(&l, seat, &mut m.cover);
        if !pools::within_reach(&l, &t, &c.slope, &m.cover, seat) {
            return Err(Flaw::Parched);
        }
    }
    let bare = vec![false; CELLS];
    let mut built = vec![Built::Open; CELLS];
    go_on()?;
    let ways = Ways::chart(&l, &t, &c, &m.cover, &bare, &built);
    let mut trips = from(&seats, ways.between_seats());
    if !in_reach(&seats, &trips) {
        return Err(Flaw::CutOff);
    }
    let ground = places::buildable(&t, &c, &m.cover);
    if even_out(&mut seats, &trips, &ground) {
        trips = from(&seats, ways.between_seats());
    }
    let seats = seats;
    if !l.plan.isles.is_empty() {
        // Isles strung from edge to edge part the sea, and only its larger piece
        // leads anywhere.
        let wet: Vec<bool> = (0..CELLS).map(|i| l.sea[i] && in_play(i, 0)).collect();
        let (id, sizes) = pieces(SIDE, &wet);
        let main = (1..sizes.len()).max_by_key(|&k| (sizes[k], std::cmp::Reverse(k))).unwrap_or(0) as u32;
        if !seats.iter().all(|&s| cove(|i| id[i] == main, &ground, s)) {
            return Err(Flaw::Landlocked);
        }
    }
    places::clear_camps(&seats, &t, &c, &mut m.cover);
    let from_seats = |step: &[u32]| from(&seats, step);
    // Roads even out a little, never this much.
    if to_enemies(&seats, &trips) > 40 {
        return Err(Flaw::UnfairEnemy);
    }
    let city = places::found_city(&l, &t, &c, &mut m.cover, &trips, &mut built).ok_or(Flaw::NoCity)?;

    let mut roads = roads::Roads::new(crew, seed, &t, &c, &m.cover, &built);
    let gates = t.passages.iter().filter_map(|p| p.closing.iter().copied().filter(|&i| t.walkable[i] && in_play(i, 1)).min_by_key(|&i| (gap2(i, p.gate.cell), i)));
    let mut stops: Vec<usize> = seats.iter().copied().chain([city]).chain(gates).collect();
    let mut seen = std::collections::BTreeSet::new();
    stops.retain(|s| seen.insert(*s));
    roads.link(&stops);

    go_on()?;
    let ways = Ways::chart(&l, &t, &c, &m.cover, &roads.on, &built);
    let walks = from_seats(&ways.step);
    let trips = if ways.sail.is_empty() { walks.clone() } else { from_seats(&ways.sail) };
    let mut survey = Survey { crew, l: &l, t: &t, c: &c, seats: &seats, city, walks, trips, road: &roads.on, built: &mut built };
    let places = places::settle(&mut survey, &mut m, &mut dice)?;
    let mut ends: Vec<usize> = places.sites.iter().map(|s| s.1).collect();
    ends.extend(places.landmarks.iter().filter(|(k, _)| matches!(k, Landmark::Harbour | Landmark::Shrine)).map(|k| k.1));
    let full: std::collections::BTreeSet<usize> = places.nodes.iter().map(|n| n.cell).collect();
    roads.reach(&ends, &seats, &full, &built);
    roads.stop_at_gates(&built);
    for b in built.iter_mut().filter(|b| **b == Built::Street) {
        *b = Built::House;
    }

    let ways = Ways::chart(&l, &t, &c, &m.cover, &roads.on, &built);
    let walks = from_seats(&ways.step);
    let trips = if ways.sail.is_empty() { walks.clone() } else { from_seats(&ways.sail) };
    let free: Vec<bool> = places.buildable.iter().zip(&roads.on).map(|(ground, road)| *ground && !road).collect();
    if seats.iter().any(|&s| room(&free, s, 12) < TOWN) {
        return Err(Flaw::Cramped);
    }
    judge(&seats, city, &places, &walks, &trips)?;
    go_on()?;
    Ok(finish(crew, Finished { l, t, c, m, places, roads, seats, built }))
}

/// Whoever lives on an isle has as many neighbours there as anyone else.
fn shares_evenly(l: &Layout) -> bool {
    let land: Vec<bool> = l.sea.iter().map(|s| !s).collect();
    let (isle, _) = pieces(SIDE, &land);
    let mut homes: BTreeMap<u32, usize> = BTreeMap::new();
    for &s in &l.seating.seats {
        *homes.entry(isle[s]).or_default() += 1;
    }
    let mut counts = homes.into_values();
    let first = counts.next();
    counts.all(|n| Some(n) == first)
}

/// Whether a harbour can stand near enough to a Keep to belong to its town.
fn cove(sea: impl Fn(usize) -> bool, ground: &[bool], seat: usize) -> bool {
    disc(seat, 24).any(|(i, _)| {
        in_play(i, 4) && room(ground, i, 1) == 9 && [i + 2, i - 2, i + 2 * SIDE, i - 2 * SIDE].iter().any(|&j| sea(j))
    })
}

fn in_reach(seats: &[usize], trips: &[Vec<u32>]) -> bool {
    trips.iter().all(|t| seats.iter().all(|&s| t[s] != SHUT))
}

/// Tiles within twelve of a keep that a town must be able to build on.
const TOWN: usize = 400;

fn room(ground: &[bool], i: usize, reach: i32) -> usize {
    (-reach..=reach)
        .flat_map(|dy| (-reach..=reach).map(move |dx| i as i32 + dy * SIDE as i32 + dx))
        .filter(|&j| ground[j as usize])
        .count()
}

/// Shift keeps a few tiles about their yards until each has room for its town
/// and its nearest enemy as far off as anyone's. Says whether any moved.
fn even_out(seats: &mut [usize], trips: &[Vec<u32>], ground: &[bool]) -> bool {
    const YARD: i32 = 7;
    let first = seats.to_vec();
    // Roads will take some of it.
    let want = TOWN + 50;
    let shifts: Vec<Vec<(usize, i64)>> = first
        .iter()
        .map(|&s| {
            let level = |i: usize| in_play(i, 24) && room(ground, i, 3) == 49;
            let yard = disc(s, YARD).map(|(i, _)| i).filter(|&i| i == s || level(i));
            yard.map(|i| (i, want.saturating_sub(room(ground, i, 12)) as i64 * 4)).collect()
        })
        .collect();
    let mut lack: Vec<i64> = shifts.iter().zip(&first).map(|(own, s)| own.iter().find(|o| o.0 == *s).map_or(0, |o| o.1)).collect();
    // Both ends of a way may move; each is measured from where the other began.
    let way = |now: &[usize], a: usize, b: usize| {
        let both = i64::from(trips[a][now[b]]) + i64::from(trips[b][now[a]]);
        (both - i64::from(trips[a][first[b]])).max(1)
    };
    let gap = |now: &[usize]| {
        let nearest = |a: usize| (0..now.len()).filter(|&b| b != a).map(|b| way(now, a, b)).min().unwrap_or(1);
        let (lo, hi) = (0..now.len()).map(nearest).fold((i64::MAX, 1), |(lo, hi), v| (lo.min(v), hi.max(v)));
        (hi - lo) * 1000 / hi
    };
    let mut now = gap(seats) + lack.iter().sum::<i64>();
    while now > 60 {
        let mut best = (now, 0, (0, 0));
        for (k, own) in shifts.iter().enumerate() {
            let old = seats[k];
            let others = lack.iter().sum::<i64>() - lack[k];
            for &to in own {
                seats[k] = to.0;
                best = best.min((gap(seats) + others + to.1, k, to));
            }
            seats[k] = old;
        }
        if best.0 >= now {
            break;
        }
        now = best.0;
        (seats[best.1], lack[best.1]) = best.2;
    }
    seats != first
}

/// How unlike the ways from each seat to its nearest enemy are, in percent.
fn to_enemies(seats: &[usize], trips: &[Vec<u32>]) -> u32 {
    let nearest = |a: usize| seats.iter().enumerate().filter(|(b, _)| *b != a).map(|(_, &s)| trips[a][s]).min().unwrap_or(1);
    spread((0..seats.len()).map(nearest))
}

/// The promises every map makes, measured on the finished ground.
fn judge(seats: &[usize], city: usize, places: &Places, walks: &[Vec<u32>], trips: &[Vec<u32>]) -> Result<(), Flaw> {
    use crate::map::SiteKind;
    const SITE_SPREAD: u32 = 15;
    const ENEMY_SPREAD: u32 = 25;
    // By number of players: many seats cannot all lie on one ring, and allies
    // make up for what is left.
    const CITY_SPREAD: [u32; MOST_PLAYERS + 1] = [15, 15, 15, 18, 22, 30, 38, 46, 52];
    let nearest = |to: &[usize]| spread(walks.iter().map(|w| to.iter().map(|&i| w[i]).min().unwrap_or(SHUT)));
    for kind in [SiteKind::Village, SiteKind::Well, SiteKind::Khan] {
        let all: Vec<usize> = places.sites.iter().filter(|s| s.0 == kind).flat_map(|s| places::doors(kind, s.1)).collect();
        if nearest(&all) > SITE_SPREAD {
            return Err(Flaw::Unfair(kind));
        }
    }
    let lodes: Vec<usize> = places.landmarks.iter().filter(|m| m.0 == Landmark::Lode).map(|m| m.1).collect();
    if nearest(&lodes) > SITE_SPREAD {
        return Err(Flaw::UnfairLode);
    }
    if to_enemies(seats, trips) > ENEMY_SPREAD {
        return Err(Flaw::UnfairEnemy);
    }
    let gates = places::doors(SiteKind::City, city);
    if spread(trips.iter().map(|t| gates.iter().map(|&i| t[i]).min().unwrap_or(SHUT))) > CITY_SPREAD[seats.len()] {
        return Err(Flaw::UnfairCity);
    }
    Ok(())
}

struct Finished {
    l: Layout,
    t: Terrain,
    c: Climate,
    m: mosaic::Mosaic,
    places: Places,
    roads: roads::Roads,
    seats: Vec<usize>,
    built: Vec<Built>,
}

fn finish(crew: Crew, f: Finished) -> World {
    let Finished { l, t, c, mut m, mut places, roads, seats, built } = f;
    let parcels = std::mem::take(&mut places.parcels);
    let play: Vec<usize> = (0..CELLS).filter(|&i| in_play(i, 0)).collect();

    // Number the provinces that reach the playable square, by first tile.
    let mut number: BTreeMap<u16, u16> = BTreeMap::new();
    let mut province = Vec::with_capacity(play.len());
    for &i in &play {
        let next = number.len() as u16;
        province.push(*number.entry(m.province[i]).or_insert(next));
    }
    let mut anchors: Vec<(i32, usize)> = vec![(i32::MAX, 0); number.len()];
    for (k, &i) in play.iter().enumerate() {
        let best = &mut anchors[province[k] as usize];
        *best = (*best).min((gap2(m.anchors[m.province[i] as usize], i), i));
    }
    let provinces = anchors.into_iter().map(|(_, i)| Province { anchor: tile_of(i) }).collect();
    let province_at = |i: usize| number.get(&m.province[i]).copied().unwrap_or(0);

    let mut contacts: BTreeMap<(u16, u16), u32> = BTreeMap::new();
    for &i in &play {
        for j in [i + 1, i + SIDE] {
            let (a, b) = (m.province[i], m.province[j]);
            if in_play(j, 0) && a != b && t.walkable[i] && t.walkable[j] {
                let (a, b) = (number[&a], number[&b]);
                *contacts.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    let borders = contacts.into_iter().filter(|(_, n)| *n >= 3).map(|(pair, _)| pair).collect();

    let mut crossings: Vec<Crossing> = t.passages.iter().filter_map(|p| crossing(&l, p, &province_at)).collect();
    crossings.extend(straits(crew, &l, &t, &province_at));
    let rivers = l
        .threads()
        .map(|line| line.iter().filter(|&&i| in_play(i, 0)).map(|&i| tile_of(i)).collect::<Vec<Tile>>())
        .filter(|line| line.len() > 1)
        .collect();
    let open = within_reach(&l, &t, &built, &seats);
    for i in (0..CELLS).filter(|&i| t.ford[i] && in_play(i, 0) && !open[i]) {
        m.cover[i] = Cover::River;
    }
    let world_seats = seats.iter().map(|&s| Seat { keep: tile_of(s), region: 0 }).collect();
    World {
        walkable: play.iter().map(|&i| open[i]).collect(),
        // Roads too: one runs up to every Keep, and no wall could close otherwise.
        buildable: play.iter().map(|&i| open[i] && places.buildable[i]).collect(),
        cliffs: play.iter().map(|&i| !t.walkable[i] && !l.water(i)).collect(),
        lie: play.iter().map(|&i| mosaic::lie(&c, i)).collect(),
        province,
        seats: world_seats,
        sites: places.sites.iter().map(|&(kind, i)| SiteSeed { kind, at: tile_of(i) }).collect(),
        nodes: places
            .nodes
            .iter()
            .map(|n| NodeSeed { kind: n.kind, pos: tile_of(n.cell).centre(), amount: n.amount, regen: n.regen })
            .collect(),
        provinces,
        crossings,
        borders,
        roads: roads.tracks.iter().map(|t| t.cells.iter().map(|&i| tile_of(i)).collect()).collect(),
        rivers,
        landscape: landscape::paint(landscape::Parts { crew, l: &l, t: &t, c: &c, cover: m.cover, roads: &roads, parcels, places: &places }),
    }
}

/// Ground somebody can come to, on foot from a home or by boat. A shelf shut in
/// among the rocks is closed, or men would be sent to it in vain.
fn within_reach(l: &Layout, t: &Terrain, built: &[Built], seats: &[usize]) -> Vec<bool> {
    let open: Vec<bool> = (0..CELLS).map(|i| in_play(i, 0) && t.walkable[i] && built[i] == Built::Open).collect();
    let (piece, sizes) = pieces(SIDE, &open);
    let mut known = vec![false; sizes.len()];
    for &s in seats {
        known[piece[s] as usize] = true;
    }
    let sea: Vec<bool> = (0..CELLS).map(|i| l.sea[i] && in_play(i, 0)).collect();
    let (basin, sizes) = pieces(SIDE, &sea);
    // Piece nought is everything that is not sea.
    let main = (1..sizes.len()).max_by_key(|&k| (sizes[k], std::cmp::Reverse(k))).unwrap_or(usize::MAX);
    for i in (0..CELLS).filter(|&i| open[i] && beside(SIDE, i).any(|j| basin[j] as usize == main)) {
        known[piece[i] as usize] = true;
    }
    known[0] = false;
    piece.iter().map(|&k| known[k as usize]).collect()
}

/// A gate as the two ends of the line that shuts it.
fn crossing(l: &Layout, p: &passes::Passage, province_at: &impl Fn(usize) -> u16) -> Option<Crossing> {
    let kind = match p.gate.opening {
        Opening::Gap => GateKind::Gap,
        Opening::Pass => GateKind::Pass,
        Opening::High => GateKind::HighPass,
        Opening::Ramp => GateKind::Ramp,
        Opening::Gorge => GateKind::WaterGap,
        Opening::Ford | Opening::Causeway => GateKind::Ford,
        Opening::Bridge => GateKind::Bridge,
    };
    let side = |i: usize| match p.gate.on {
        On::Barrier(k) => l.ramparts[k].side[i],
        On::River => l.course_at(p.gate.cell).map_or(Fx::ZERO, |c| c.side[i]),
    };
    let first = *p.closing.first()?;
    let far = |from: usize| p.closing.iter().copied().max_by_key(|&i| (gap2(from, i), std::cmp::Reverse(i)));
    let a = far(first)?;
    let b = far(a)?;
    let beyond = |left: bool| {
        let reach = 14;
        disc(p.gate.cell, reach).filter(|&(i, _)| in_play(i, 0) && (side(i) > Fx::ZERO) == left && side(i).abs() > 7).min_by_key(|&(i, d)| (d, i)).map_or_else(|| province_at(p.gate.cell), |(i, _)| province_at(i))
    };
    Some(Crossing { kind, from: beyond(true), to: beyond(false), a: tile_of(a), b: tile_of(b) })
}

/// The narrowest water between each pair of neighbouring shores.
fn straits(crew: Crew, l: &Layout, t: &Terrain, province_at: &impl Fn(usize) -> u16) -> Vec<Crossing> {
    const WIDEST: i32 = 70;
    if l.plan.isles.is_empty() {
        return Vec::new();
    }
    let land: Vec<bool> = (0..CELLS).map(|i| t.walkable[i] && in_play(i, 0)).collect();
    let coast = sweep(&land, 300);
    let (piece, _) = pieces(SIDE, &coast);
    let near = distance(crew, &coast);
    let mut narrow: BTreeMap<(u32, u32), (i32, usize, usize)> = BTreeMap::new();
    for i in (0..CELLS).filter(|&i| l.sea[i] && in_play(i, 1)) {
        for j in [i + 1, i + SIDE] {
            let (a, b) = (near.to[i] as usize, near.to[j] as usize);
            let (pa, pb) = (piece[a], piece[b]);
            if l.sea[j] && pa != pb && pa != 0 && pb != 0 {
                let (key, ends) = if pa < pb { ((pa, pb), (a, b)) } else { ((pb, pa), (b, a)) };
                let best = narrow.entry(key).or_insert((i32::MAX, 0, 0));
                *best = (*best).min((gap2(a, b), ends.0, ends.1));
            }
        }
    }
    narrow
        .into_values()
        .filter(|(gap, _, _)| *gap <= WIDEST * WIDEST)
        .map(|(_, a, b)| Crossing { kind: GateKind::Strait, from: province_at(a), to: province_at(b), a: tile_of(a), b: tile_of(b) })
        .collect()
}
