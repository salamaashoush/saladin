//! What generated ground promises its players, measured from outside the
//! generator.

use saladin_sim::map::{SiteSeed, GateKind, RegionId};
use saladin_sim::worldgen::{ChannelKind, Cover, Family, LAYERS, Landmark, ReachEnd, ReachPoint};
use saladin_sim::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

const SITE_SPREAD: f64 = 0.15;

fn lay(seed: u64, theatre: Theatre, players: u8) -> GameMap {
    GameMap::generate(MapSpec { seed, theatre, players })
}

fn every_kind(seeds: std::ops::RangeInclusive<u64>, players: &[u8]) -> impl Iterator<Item = GameMap> {
    seeds.flat_map(move |seed| {
        players.iter().flat_map(move |&n| Theatre::ALL.iter().map(move |&theatre| lay(seed, theatre, n)))
    })
}

fn tiles(map: &GameMap) -> impl Iterator<Item = Tile> + use<> {
    let size = map.size();
    (0..size * size).map(move |i| Tile::new(i % size, i / size))
}

fn index(map: &GameMap, t: Tile) -> usize {
    map.index(t).expect("a tile of the map")
}

/// Marching cost in tiles from one place to every tile.
fn march(map: &GameMap, from: Tile) -> Vec<f64> {
    let size = map.size();
    let step: Vec<Option<f64>> = tiles(map)
        .map(|t| map.passable(Domain::Land, t).then(|| map.move_cost(Domain::Land, t).to_num::<f64>()))
        .collect();
    let mut cost = vec![f64::INFINITY; step.len()];
    let mut heap = BinaryHeap::from([Reverse((0u64, index(map, from)))]);
    cost[index(map, from)] = 0.0;
    while let Some(Reverse((w, i))) = heap.pop() {
        if w > (cost[i] * 1024.0) as u64 {
            continue;
        }
        let at = Tile::new(i as i32 % size, i as i32 / size);
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            let open = |t: Tile| map.index(t).and_then(|j| step[j].map(|s| (j, s)));
            let Some((j, there)) = open(at.step(dx, dy)) else { continue };
            if dx != 0 && dy != 0 && (open(at.step(dx, 0)).is_none() || open(at.step(0, dy)).is_none()) {
                continue;
            }
            let long = if dx != 0 && dy != 0 { std::f64::consts::SQRT_2 } else { 1.0 };
            let next = cost[i] + (step[i].unwrap_or(1.0) + there) / 2.0 * long;
            if next + 1e-9 < cost[j] {
                cost[j] = next;
                heap.push(Reverse(((next * 1024.0) as u64, j)));
            }
        }
    }
    cost
}

fn spread(values: &[f64]) -> f64 {
    let (lo, hi) = values.iter().fold((f64::INFINITY, 0.0f64), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    (hi - lo) / hi
}

#[test]
fn the_number_of_threads_never_shows() {
    for &theatre in Theatre::ALL {
        let spec = MapSpec { seed: 5, theatre, players: 5 };
        let alone = GameMap::generate_on(spec, 1);
        for threads in [2, 3, 7] {
            let crowd = GameMap::generate_on(spec, threads);
            assert_eq!(alone.digest(), crowd.digest(), "{spec:?} on {threads}");
            let (a, b) = (alone.landscape().unwrap(), crowd.landscape().unwrap());
            assert!(a.ground == b.ground && a.water == b.water && a.flow == b.flow, "{spec:?} on {threads}");
            assert!(a.moisture == b.moisture && a.temperature == b.temperature && a.weights == b.weights);
            assert!(a.shore == b.shore && a.road == b.road && a.rejected == b.rejected);
        }
    }
}

/// A changed number here means every peer must run the same build again.
#[test]
fn known_seeds_lay_known_ground() {
    let digests: Vec<String> = Theatre::ALL
        .iter()
        .flat_map(|&theatre| [(1, 2), (7, 4), (23, 8)].map(|(seed, players)| format!("{:016x}", lay(seed, theatre, players).digest())))
        .collect();
    assert_eq!(digests, GOLDEN);
}

const GOLDEN: [&str; 12] = [
    "d5c87d0963faca6e", "c63ff7d4498b14c7", "067e499b1684a60e", "4f31af1c8f128908",
    "bfcdab2a317fa494", "87d418d23ded058c", "4218dc237c9d031b", "b0eb50612e6349f8",
    "d94fe1e625bb9e64", "4576ed937f807881", "16ba919f3d68b97e", "36fc2f9f78cef2a2",
];

#[test]
fn nobody_starts_nearer_to_anything() {
    for players in 2..=8 {
        for map in every_kind(1..=3, &[players]) {
            let spec = map.spec();
            let marches: Vec<Vec<f64>> = map.seats().iter().map(|s| march(&map, s.keep)).collect();
            let nearest = |to: &[Tile]| -> Vec<f64> {
                marches.iter().map(|m| to.iter().map(|&t| m[index(&map, t)]).fold(f64::INFINITY, f64::min)).collect()
            };
            for kind in [SiteKind::Village, SiteKind::Well, SiteKind::Khan] {
                let all: Vec<Tile> = map.plan().sites.iter().filter(|s| s.kind == kind).flat_map(|s| {
                    // The middle of a site is built over; one comes to its sides.
                    let door = if s.kind.covers(0, 0) { s.kind.reach() + 1 } else { 0 };
                    [(door, 0), (-door, 0), (0, door), (0, -door)].map(|(dx, dy)| s.at.step(dx, dy))
                }).collect();
                let near = nearest(&all);
                assert!(spread(&near) <= SITE_SPREAD, "{spec:?} {kind:?}: {near:.0?}");
            }
            let lodes: Vec<Tile> = map.landscape().unwrap().landmarks.iter().filter(|m| m.0 == Landmark::Lode).map(|m| m.1).collect();
            let near = nearest(&lodes);
            assert!(spread(&near) <= SITE_SPREAD, "{spec:?} lodes: {near:.0?}");
        }
    }
}

/// The places nobody starts beside lean one to each side, and the City to none.
#[test]
fn what_lies_between_two_lords_favours_neither() {
    let (mut maps, mut lopsided) = (0, 0);
    for map in every_kind(1..=8, &[2]).filter(|m| m.spec().theatre != Theatre::Isles) {
        let marches: Vec<Vec<f64>> = map.seats().iter().map(|s| march(&map, s.keep)).collect();
        let to = |s: &SiteSeed| -> Vec<f64> {
            let door = if s.kind.covers(0, 0) { s.kind.reach() + 1 } else { 0 };
            let sides = [(door, 0), (-door, 0), (0, door), (0, -door)].map(|(dx, dy)| index(&map, s.at.step(dx, dy)));
            marches.iter().map(|m| sides.iter().map(|&i| m[i]).fold(f64::INFINITY, f64::min)).collect()
        };
        for city in map.plan().sites.iter().filter(|s| s.kind == SiteKind::City) {
            assert!(spread(&to(city)) <= 0.18, "{:?}: {:.0?}", map.spec(), to(city));
        }
        for kind in [SiteKind::Village, SiteKind::Well] {
            let all: Vec<Vec<f64>> = map.plan().sites.iter().filter(|s| s.kind == kind).map(to).collect();
            let ours = all.iter().filter(|d| d[0] < d[1]).count();
            maps += 1;
            lopsided += i32::from(ours.abs_diff(all.len() - ours) > 1);
        }
    }
    assert!(lopsided * 4 <= maps, "{lopsided} of {maps}");
}

/// Lengths of shore to the square root of the area it holds: 4 for a square or
/// a disc laid out in tiles, more the more it winds.
fn winding(lake: &[bool], side: usize) -> f64 {
    let wet = |i: usize| lake[i];
    let inside = (1..side - 1).flat_map(|y| (1..side - 1).map(move |x| y * side + x)).filter(|&i| wet(i));
    let (area, shore) = inside.fold((0, 0), |(area, shore), i| {
        (area + 1, shore + [i - 1, i + 1, i - side, i + side].iter().filter(|&&j| !wet(j)).count())
    });
    shore as f64 / f64::from(area).sqrt()
}

/// Without the round pools that springs feed beside a Keep.
fn without_pools(lake: &[bool], side: usize) -> Vec<bool> {
    const LARGEST_POOL: usize = 90;
    let mut out = lake.to_vec();
    let mut seen = vec![false; lake.len()];
    for start in (0..lake.len()).filter(|&i| lake[i]) {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut whole = vec![start];
        let mut n = 0;
        while n < whole.len() {
            let i = whole[n];
            n += 1;
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(side), i + side] {
                if lake.get(j) == Some(&true) && !std::mem::replace(&mut seen[j], true) {
                    whole.push(j);
                }
            }
        }
        if whole.len() <= LARGEST_POOL {
            whole.into_iter().for_each(|i| out[i] = false);
        }
    }
    out
}

/// A river may pass one home and miss the next; sweet water is owed to both.
#[test]
fn every_home_has_sweet_water_it_can_build_beside() {
    for players in [2, 5, 8] {
        for map in every_kind(1..=4, &[players]) {
            for seat in map.seats() {
                let near = (-24..=24).flat_map(|y| (-24..=24).map(move |x| seat.keep.step(x, y)));
                let sites = near.filter(|&t| {
                    placement::covered(BuildingKind::Noria, t, 0).all(|t| map.buildable(t) || placement::is_bank(&map, t))
                        && placement::border(BuildingKind::Noria, t, 0).iter().any(|&t| map.is_fresh_water(t))
                });
                assert!(sites.count() >= 3, "{:?}: nowhere for a wheel by {:?}", map.spec(), seat.keep);
            }
        }
    }
}

#[test]
fn lakes_have_coves_and_spits() {
    let found: Vec<f64> = every_kind(1..=8, &[2])
        .filter_map(|map| {
            let l = map.landscape().unwrap();
            let lake = without_pools(&l.cover.iter().map(|&c| c == Cover::Lake).collect::<Vec<_>>(), l.side);
            lake.contains(&true).then(|| winding(&lake, l.side))
        })
        .collect();
    assert!(found.len() > 12, "only {} maps with a lake", found.len());
    assert!(found.iter().all(|&w| w > 5.0), "{found:.1?}");
    assert!(found.iter().sum::<f64>() / found.len() as f64 > 7.5, "{found:.1?}");
}

/// Everything within a home's reach, counted by kind.
#[test]
fn homes_hold_equal_stock_and_equal_soil() {
    for map in every_kind(4..=6, &[2, 4, 8]) {
        let spec = map.spec();
        let marches: Vec<Vec<f64>> = map.seats().iter().map(|s| march(&map, s.keep)).collect();
        let soils: Vec<f64> = marches
            .iter()
            .map(|m| {
                let mut best: Vec<f64> = tiles(&map)
                    .filter(|t| map.buildable(*t) && m[index(&map, *t)] <= 30.0)
                    .map(|t| map.tile(t).soil.to_num())
                    .collect();
                best.sort_by(|a, b| b.total_cmp(a));
                best.iter().take(300).sum()
            })
            .collect();
        assert!(spread(&soils) <= SITE_SPREAD, "{spec:?} soil {soils:.0?}");
        // The iron of a lode belongs to the lode, whose distance is measured above.
        let lodes: Vec<V2> = map.landscape().unwrap().landmarks.iter().filter(|m| m.0 == Landmark::Lode).map(|m| m.1.centre()).collect();
        for kind in [NodeKind::Timber, NodeKind::Stone, NodeKind::Iron, NodeKind::Herd, NodeKind::Pitch] {
            let share: Vec<f64> = (0..marches.len())
                .map(|seat| {
                    let own = |n: &&NodeSeed| {
                        let i = index(&map, Tile::under(n.pos));
                        let loose = kind != NodeKind::Iron || lodes.iter().all(|l| dist(*l, n.pos) > 8);
                        n.kind == kind && loose && marches[seat][i] < 46.0 && marches.iter().all(|m| m[i] >= marches[seat][i])
                    };
                    map.nodes().iter().filter(own).map(|n| f64::from(n.amount)).sum()
                })
                .collect();
            assert!(spread(&share) <= SITE_SPREAD, "{spec:?} {kind:?} {share:?}");
        }
    }
}

#[test]
fn every_seat_meets_every_other_by_land_or_sea() {
    for map in every_kind(1..=4, &[2, 5, 8]) {
        let sea = map.main_sea();
        let mut ports: Vec<RegionId> = tiles(&map)
            .filter(|t| map.passable(Domain::Land, *t))
            .filter(|t| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| sea.is_some() && map.region(Domain::Sea, t.step(dx, dy).centre()) == sea))
            .filter_map(|t| map.region(Domain::Land, t.centre()))
            .collect();
        ports.sort_unstable();
        ports.dedup();
        assert_eq!(map.seats().len(), usize::from(map.spec().players));
        for a in map.seats() {
            for b in map.seats() {
                assert!(a.region == b.region || (ports.contains(&a.region) && ports.contains(&b.region)), "{:?}", map.spec());
            }
        }
    }
}

#[test]
fn isles_seat_nobody_alone_beside_a_crowd() {
    for seed in 1..=8 {
        for players in [3, 4, 6, 8] {
            let map = lay(seed, Theatre::Isles, players);
            let mut homes: BTreeMap<RegionId, usize> = BTreeMap::new();
            for s in map.seats() {
                *homes.entry(s.region).or_default() += 1;
            }
            let mut counts: Vec<usize> = homes.into_values().collect();
            counts.dedup();
            assert_eq!(counts.len(), 1, "{:?}", map.spec());
        }
    }
}

/// Rivers are crossed at their fords and bridges and nowhere else.
#[test]
fn a_river_is_only_waded_where_the_plan_says() {
    for map in every_kind(1..=4, &[4]) {
        let g = map.landscape().unwrap();
        let crossings: Vec<V2> = map
            .plan()
            .crossings
            .iter()
            .filter(|c| matches!(c.kind, GateKind::Ford | GateKind::Bridge))
            .map(|c| c.a.centre().add(c.b.centre()).scale(fx!("0.5")))
            .collect();
        for t in tiles(&map) {
            let i = (t.ty as usize + g.apron) * g.side + t.tx as usize + g.apron;
            match g.cover[i] {
                Cover::River | Cover::Lake | Cover::Brine => assert!(!map.passable(Domain::Land, t), "{:?} {t:?}", map.spec()),
                Cover::Ford => {
                    assert!(map.passable(Domain::Land, t));
                    assert!(crossings.iter().any(|c| dist(*c, t.centre()) < 16), "{:?}: stray ford at {t:?}", map.spec());
                }
                _ => {}
            }
        }
    }
}

/// Shutting every gate splits the country; a wall that leaks would not.
#[test]
fn shut_gates_part_the_country() {
    for map in every_kind(1..=5, &[4]) {
        if map.spec().theatre == Theatre::Isles {
            continue;
        }
        let shut: Vec<(V2, V2)> = map.plan().crossings.iter().map(|c| (c.a.centre(), c.b.centre())).collect();
        assert!(shut.len() >= 2, "{:?}", map.spec());
        let near = |p: V2, (a, b): (V2, V2)| {
            let d = b.sub(a);
            let along = if d.len2() > 0 { ((p.sub(a).x * d.x + p.sub(a).y * d.y) / d.len2()).clamp(ZERO, ONE) } else { ZERO };
            dist(p, a.add(d.scale(along)))
        };
        let open: Vec<bool> = tiles(&map)
            .map(|t| map.passable(Domain::Land, t) && shut.iter().all(|&g| near(t.centre(), g) > 3))
            .collect();
        let land = open.iter().filter(|o| **o).count();
        let size = map.size() as usize;
        let mut seen = vec![false; open.len()];
        let mut largest = 0;
        for start in 0..open.len() {
            if seen[start] || !open[start] {
                continue;
            }
            seen[start] = true;
            let (mut stack, mut n) = (vec![start], 0);
            while let Some(i) = stack.pop() {
                n += 1;
                let (x, y) = (i % size, i / size);
                for j in [(x > 0).then(|| i - 1), (x + 1 < size).then_some(i + 1), (y > 0).then(|| i - size), (y + 1 < size).then_some(i + size)] {
                    if let Some(j) = j.filter(|&j| open[j] && !seen[j]) {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            largest = largest.max(n);
        }
        assert!(largest * 100 < land * 85, "{:?}: {largest} of {land} still hang together", map.spec());
    }
}

#[test]
fn the_drawn_water_and_the_walked_ground_agree() {
    for map in every_kind(2..=3, &[4]) {
        for t in tiles(&map) {
            let p = t.centre();
            assert_eq!(map.point_clear(Domain::Land, p), map.passable(Domain::Land, t), "{:?} land {t:?}", map.spec());
            assert_eq!(map.point_clear(Domain::Sea, p), map.passable(Domain::Sea, t), "{:?} sea {t:?}", map.spec());
            if let Some(water) = map.water(p) {
                assert!(water > map.ground(p));
            }
        }
    }
}

#[test]
fn rivers_run_downhill_and_stay_wet() {
    for map in every_kind(1..=3, &[4]) {
        for river in &map.plan().rivers {
            let mut last: Option<Fx> = None;
            for t in river {
                let level = map.water(t.centre()).unwrap_or_else(|| panic!("{:?}: dry river at {t:?}", map.spec()));
                if let Some(above) = last {
                    assert!(level <= above + fx!("0.02"), "{:?}: uphill at {t:?}: {above} to {level}", map.spec());
                }
                last = Some(level);
            }
        }
    }
}

/// A channel starts at a spring, a lake, the edge of the country or as a
/// trickle, and ends in larger water, off the map, or as a wadi running dry.
#[test]
fn no_channel_starts_or_stops_in_the_middle_of_nowhere() {
    let trickle = fx!("0.4");
    for map in every_kind(1..=4, &[2, 6, 8]) {
        let (spec, g) = (map.spec(), map.landscape().unwrap());
        let cell = |p: V2| {
            let at = |v: Fx| (v + g.apron as i64 * ONE).floor().to_num::<usize>();
            at(p.y) * g.side + at(p.x)
        };
        let at_edge = |p: V2| {
            let (x, y) = (cell(p) % g.side, cell(p) / g.side);
            x.min(y) < 4 || x.max(y) + 4 >= g.side
        };
        let still = |p: V2| g.shore[cell(p)] < 2;
        let open = |c: Cover| matches!(c, Cover::Lake | Cover::Brine | Cover::Deep | Cover::Shoal | Cover::Reef);
        let pooled = |p: V2| {
            let (x, y) = (cell(p) % g.side, cell(p) / g.side);
            (y.saturating_sub(4)..(y + 5).min(g.side)).any(|y| (x.saturating_sub(4)..(x + 5).min(g.side)).any(|x| open(g.cover[y * g.side + x])))
        };
        assert!(g.reaches.iter().any(|r| r.kind != ChannelKind::Trunk), "{spec:?} has no brook at all");
        let mut lined = vec![false; g.side * g.side];
        for (n, reach) in g.reaches.iter().enumerate() {
            let (head, mouth) = (reach.points[0], reach.points[reach.points.len() - 1]);
            let meets = |p: ReachPoint| g.reaches.iter().enumerate().any(|(o, r)| o != n && r.points.iter().any(|q| dist2(q.at, p.at) <= 2));
            assert!(at_edge(head.at) || still(head.at) || head.width <= trickle || meets(head), "{spec:?} {:?} starts at {head:?}", reach.kind);
            let dries = reach.kind == ChannelKind::Wadi && mouth.width <= trickle;
            assert!(at_edge(mouth.at) || still(mouth.at) || dries || meets(mouth), "{spec:?} {:?} stops at {mouth:?}", reach.kind);
            assert!(reach.to != ReachEnd::Ground || dries || meets(mouth), "{spec:?} {:?} is said to sink at {mouth:?}", reach.kind);
            assert_eq!(reach.seasonal, reach.kind == ChannelKind::Wadi);
            if reach.kind == ChannelKind::Trunk {
                let joins = |p: V2| g.reaches.iter().enumerate().any(|(o, r)| o != n && r.kind == ChannelKind::Trunk && r.points.iter().any(|q| dist2(q.at, p) <= 25));
                for end in [head.at, mouth.at] {
                    assert!(at_edge(end) || pooled(end) || joins(end), "{spec:?}: a river ends in a field at {end:?}");
                }
            }
            for pair in reach.points.windows(2) {
                assert!(dist2(pair[0].at, pair[1].at) <= 2, "{spec:?}: a gap at {pair:?}");
                assert!(pair[1].level <= pair[0].level + fx!("0.02"), "{spec:?} {:?}: uphill at {pair:?}", reach.kind);
            }
            for p in &reach.points {
                let i = cell(p.at);
                for j in [i, i.saturating_sub(1), i.saturating_sub(g.side), i + 1, i + g.side, i.saturating_sub(g.side + 1), i + g.side + 1, i + g.side - 1, i.saturating_sub(g.side - 1)] {
                    if j < lined.len() {
                        lined[j] = true;
                    }
                }
            }
        }
        for (i, cover) in g.cover.iter().enumerate() {
            if matches!(cover, Cover::Stream | Cover::Wadi) {
                assert!(lined[i], "{spec:?}: {cover:?} at cell {i} belongs to no channel");
            }
        }
    }
}

#[test]
fn fields_cover_the_farmland_and_nothing_else() {
    for map in every_kind(3..=4, &[4]) {
        let g = map.landscape().unwrap();
        let (mut farmed, mut parcelled) = (0, 0);
        for (cover, id) in g.cover.iter().zip(&g.parcel) {
            assert!(usize::from(*id) <= g.parcels.len());
            farmed += usize::from(cover.family() == Family::Field);
            parcelled += usize::from(*id != 0);
            assert!(*id == 0 || cover.family() == Family::Field);
        }
        assert!(parcelled * 10 > farmed * 7, "{:?}: {parcelled} of {farmed}", map.spec());
        assert!(!g.cliffs.is_empty() && !g.tracks.is_empty());
    }
}

#[test]
fn ploughland_keeps_to_people_and_rivers_and_snow_to_the_peaks() {
    for map in every_kind(1..=4, &[4]) {
        let g = map.landscape().unwrap();
        let towns: Vec<V2> = map.seats().iter().map(|s| s.keep).chain(map.plan().sites.iter().filter(|s| matches!(s.kind, SiteKind::Village | SiteKind::City)).map(|s| s.at)).map(|t| t.centre()).collect();
        let (mut land, mut fields, mut stray, mut snow, mut top) = (0, 0, 0, 0, Fx::ZERO);
        let mut lowest_snow = Fx::MAX;
        for t in tiles(&map) {
            let i = (t.ty as usize + g.apron) * g.side + t.tx as usize + g.apron;
            if g.shore[i] < 0 {
                continue;
            }
            land += 1;
            top = top.max(g.ground[i]);
            if g.cover[i] == Cover::Snow {
                snow += 1;
                lowest_snow = lowest_snow.min(g.ground[i]);
            }
            if g.cover[i].family() == Family::Field {
                fields += 1;
                stray += usize::from(towns.iter().all(|v| dist(*v, t.centre()) > 30) && g.shore[i] > 24);
            }
        }
        let spec = map.spec();
        assert!((3..=22).contains(&(fields * 100 / land)), "{spec:?}: {fields} fields on {land}");
        assert!(stray * 5 <= fields, "{spec:?}: {stray} of {fields} fields lie far from anyone");
        assert!(snow * 50 <= land, "{spec:?}: {snow} of {land} under snow");
        assert!(snow == 0 || lowest_snow > 7, "{spec:?}: snow at {lowest_snow} below {top}");
    }
}

/// Low ground is not crossed by walls: a height with a drop on both sides a
/// few tiles off is a rare thing outside the mountains.
#[test]
fn escarpments_have_high_country_behind_them() {
    for map in every_kind(1..=4, &[4]) {
        let g = map.landscape().unwrap();
        let (mut land, mut thin) = (0, 0);
        for t in tiles(&map) {
            let i = (t.ty as usize + g.apron) * g.side + t.tx as usize + g.apron;
            if g.shore[i] < 0 {
                continue;
            }
            land += 1;
            let falls = |step: usize| g.ground[i - step] < g.ground[i] - fx!("0.9") && g.ground[i + step] < g.ground[i] - fx!("0.9");
            thin += usize::from(g.ground[i] < 4 && [6, 6 * g.side, 4 * g.side + 4, 4 * g.side - 4].into_iter().any(falls));
        }
        let most = if map.spec().theatre == Theatre::Isles { 25 } else { 10 };
        assert!(thin * 1000 <= land * most, "{:?}: {thin} of {land} tiles stand on thin walls", map.spec());
    }
}

/// The renderer reads the same fields inside the border and past it.
#[test]
fn the_landscape_carries_on_past_the_border() {
    for map in every_kind(9..=9, &[3]) {
        let g = map.landscape().unwrap();
        let cells = g.side * g.side;
        assert_eq!(g.side, map.size() as usize + 2 * g.apron);
        assert!([g.ground.len(), g.water.len(), g.flow.len(), g.moisture.len(), g.temperature.len()].iter().all(|n| *n == cells));
        assert!([g.fertility.len(), g.slope.len(), g.shore.len(), g.road.len(), g.weights.len()].iter().all(|n| *n == cells));
        for i in 0..cells {
            assert!(g.weights[i].iter().map(|w| u32::from(*w)).sum::<u32>().abs_diff(255) <= LAYERS as u32);
            assert!((ZERO..=ONE).contains(&g.moisture[i]) && (ZERO..=ONE).contains(&g.temperature[i]) && (ZERO..=ONE).contains(&g.road[i]));
            let still = g.cover[i].family() == Family::Water && !matches!(g.cover[i], Cover::Stream | Cover::Ford);
            if still {
                assert!(g.wet[i] && g.shore[i] < 0 && g.water[i] > g.ground[i], "{:?} cell {i} {:?}", map.spec(), g.cover[i]);
            }
        }
        let t = map.seats()[0].keep;
        let i = (t.ty as usize + g.apron) * g.side + t.tx as usize + g.apron;
        assert_eq!(g.ground[i], map.ground(t.centre()));
    }
}

/// No cover smothers a map, and no two seeds look alike.
#[test]
fn every_map_is_a_varied_country() {
    for map in every_kind(1..=6, &[4]) {
        let mut covers: BTreeMap<u32, usize> = BTreeMap::new();
        let g = map.landscape().unwrap();
        let mut land = 0;
        for c in g.cover.iter().filter(|c| c.family() != Family::Water) {
            *covers.entry(c.colour()).or_default() += 1;
            land += 1;
        }
        let most = covers.values().max().unwrap();
        assert!(covers.len() >= 14 && most * 100 < land * 30, "{:?}: {} covers, {most} of {land}", map.spec(), covers.len());
    }
}
