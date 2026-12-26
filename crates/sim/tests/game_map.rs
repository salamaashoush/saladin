//! What every map owes the game, asked through `GameMap` alone so it outlives
//! any one generator.

use saladin_sim::map::NO_REGION;
use saladin_sim::placement::{Site, berth, check, covered};
use saladin_sim::*;

fn generated(players: u8, seeds: std::ops::RangeInclusive<u64>) -> impl Iterator<Item = GameMap> {
    seeds.flat_map(move |seed| {
        Theatre::ALL.iter().map(move |&theatre| GameMap::generate(MapSpec { seed, theatre, players }))
    })
}

fn tiles(map: &GameMap) -> impl Iterator<Item = Tile> + use<> {
    let size = map.size();
    (0..size).flat_map(move |ty| (0..size).map(move |tx| Tile::new(tx, ty)))
}

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The landmasses a barge can put in at.
fn shores(map: &GameMap) -> std::collections::BTreeSet<RegionId> {
    let Some(sea) = map.main_sea() else { return Default::default() };
    tiles(map)
        .filter(|t| SIDES.iter().any(|&(dx, dy)| map.region(Domain::Sea, t.step(dx, dy).centre()) == Some(sea)))
        .filter_map(|t| map.region(Domain::Land, t.centre()))
        .collect()
}

struct Fresh(Vec<V2>);

impl Site for Fresh {
    fn piece(&self, _: Tile) -> Option<(BuildingKind, bool)> {
        None
    }
    fn deposit(&self, _: Tile) -> Option<NodeKind> {
        None
    }
    fn has(&self, _: BuildingKind) -> bool {
        true
    }
    fn anchors(&self) -> &[V2] {
        &self.0
    }
}

#[test]
fn the_same_spec_lays_the_same_ground_and_another_does_not() {
    let spec = MapSpec { seed: 11, theatre: Theatre::Outremer, players: 2 };
    let a = GameMap::generate(spec);
    assert_eq!(a.digest(), std::thread::spawn(move || GameMap::generate(spec).digest()).join().unwrap());
    assert_ne!(a.digest(), GameMap::generate(MapSpec { seed: 12, ..spec }).digest());
    assert_ne!(a.digest(), GameMap::generate(MapSpec { players: 3, ..spec }).digest());
}

/// Nobody on an isle can be left without a way off it.
#[test]
fn every_islander_has_a_harbour_in_reach_of_his_keep() {
    for (players, seed) in [2, 4, 8].into_iter().flat_map(|p| (1..=12).map(move |s| (p, s))) {
        let map = GameMap::generate(MapSpec { seed, theatre: Theatre::Isles, players });
        for seat in &map.seats()[..usize::from(players)] {
            let town = Fresh(vec![seat.keep.centre()]);
            let near = (-27..=27).flat_map(|y| (-27..=27).map(move |x| (x, y))).map(|(x, y)| seat.keep.step(x, y));
            let fits = near.filter(|&t| map.contains(t)).any(|t| check(&map, &town, BuildingKind::Harbour, t, 0).is_ok());
            assert!(fits, "{:?}: no quay for the Keep at {:?}", map.spec(), seat.keep);
        }
    }
}

/// Hundred worlds, eight seats each: a Keep that fits, and the same promise of
/// timber, stone, food, iron and pitch on ground the seat can walk to.
#[test]
fn every_seat_can_found_a_town_and_feed_it() {
    for map in generated(8, 1..=25) {
        let spec = map.spec();
        assert_eq!(map.seats().len(), 8, "{spec:?}");
        for (slot, seat) in map.seats().iter().enumerate() {
            let home = seat.keep.centre();
            assert_ne!(seat.region, NO_REGION);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let t = seat.keep.step(dx, dy);
                    assert!(map.buildable(t), "{spec:?} seat {slot}: Keep on bad ground at {t:?}");
                    assert_eq!(map.region(Domain::Land, t.centre()), Some(seat.region));
                }
            }
            let near = |kind: NodeKind, reach: i32| {
                map.nodes()
                    .iter()
                    .filter(|n| n.kind == kind && dist2(n.pos, home) <= Fx::from_num(reach * reach))
                    .filter(|n| kind == NodeKind::Fish || map.connected(Domain::Land, home, n.pos))
                    .count()
            };
            assert!(near(NodeKind::Timber, 24) >= 4, "{spec:?} seat {slot}: timber");
            assert!(near(NodeKind::Stone, 24) >= 2, "{spec:?} seat {slot}: stone");
            assert!(near(NodeKind::Herd, 24) + near(NodeKind::Fish, 24) >= 2, "{spec:?} seat {slot}: food");
            assert!(near(NodeKind::Iron, 41) >= 2, "{spec:?} seat {slot}: iron");
            assert!(near(NodeKind::Pitch, 41) >= 1, "{spec:?} seat {slot}: pitch");
        }
    }
}

#[test]
fn every_seat_can_reach_every_other_by_land_or_sea() {
    for map in generated(8, 1..=12) {
        let shores = shores(&map);
        for a in map.seats() {
            for b in map.seats().iter().filter(|b| b.region != a.region) {
                let sails = shores.contains(&a.region) && shores.contains(&b.region);
                assert!(sails, "{:?}: {a:?} cannot meet {b:?}", map.spec());
            }
        }
    }
}

/// Men sent to a shelf nobody can climb would stand still.
#[test]
fn all_open_ground_can_be_come_to() {
    for map in generated(4, 1..=6) {
        let shores = shores(&map);
        for t in tiles(&map).filter(|t| map.passable(Domain::Land, *t)) {
            let here = map.region(Domain::Land, t.centre()).unwrap();
            let known = shores.contains(&here) || map.seats().iter().any(|s| s.region == here);
            assert!(known, "{:?}: {t:?} is shut in", map.spec());
        }
    }
}

#[test]
fn no_tile_is_both_ground_and_water_and_fish_live_in_the_water() {
    for map in generated(4, 1..=4) {
        for ty in 0..map.size() {
            for tx in 0..map.size() {
                let t = Tile::new(tx, ty);
                assert!(!(map.passable(Domain::Land, t) && map.passable(Domain::Sea, t)), "{t:?}");
                assert!(map.move_cost(Domain::Land, t) >= Fx::ONE);
                assert!(!map.buildable(t) || map.passable(Domain::Land, t));
            }
        }
        for n in map.nodes() {
            let domain = if n.kind == NodeKind::Fish { Domain::Sea } else { Domain::Land };
            assert!(map.passable(domain, Tile::under(n.pos)), "{:?}: {n:?}", map.spec());
        }
    }
}

/// A road runs up to every Keep, so a ring of wall has to cross it.
#[test]
fn a_wall_or_a_gate_can_stand_across_a_road() {
    let mut crossed = 0;
    for map in generated(4, 1..=4) {
        for t in tiles(&map).filter(|t| map.passable(Domain::Land, *t)) {
            let here = map.tile(t);
            if here.road && here.slope <= fx!("0.3") && biomes::biome_buildable(here.cover) {
                assert!(map.buildable(t), "{:?}: the road at {t:?} leaves a hole in the wall", map.spec());
                crossed += 1;
            }
        }
    }
    assert!(crossed > 1000, "only {crossed} tiles of road were tried");
}

#[test]
fn every_map_has_its_contested_places_where_every_seat_can_come() {
    for players in [1, 2, 4, 8] {
        for map in generated(players, 1..=6) {
            let count = |k| map.plan().sites.iter().filter(|s| s.kind == k).count();
            assert_eq!(count(SiteKind::City), 1, "{:?}", map.spec());
            assert!(count(SiteKind::Village) >= usize::from(players), "{:?}: {:?}", map.spec(), map.plan().sites);
            assert!(count(SiteKind::Well) >= 1 && count(SiteKind::Khan) >= 1, "{:?}", map.spec());
            let shores = shores(&map);
            for s in &map.plan().sites {
                let before = map.nearest_open(Domain::Land, s.at.centre(), 9).expect("open ground at its gates");
                let there = map.region(Domain::Land, before).unwrap_or(NO_REGION);
                assert_ne!(there, NO_REGION, "{:?}: {s:?} on no ground", map.spec());
                for a in map.seats() {
                    let sails = shores.contains(&there) && shores.contains(&a.region);
                    assert!(there == a.region || sails, "{:?}: {a:?} cannot come to {s:?}", map.spec());
                }
            }
        }
    }
}

#[test]
fn sites_are_solid_and_the_city_stands_in_an_open_field() {
    for players in [2, 5, 8] {
        for map in generated(players, 1..=4) {
            for s in &map.plan().sites {
                let near = |r: i32| (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy)));
                for (dx, dy) in near(7) {
                    let t = s.at.step(dx, dy);
                    if s.kind.covers(dx, dy) {
                        let taken = map.passable(Domain::Land, t) || map.buildable(t) || map.tile(t).road;
                        assert!(!taken, "{:?}: {s:?} is open at {t:?}", map.spec());
                        assert!(map.nodes().iter().all(|n| Tile::under(n.pos) != t), "{:?}: a node under {s:?}", map.spec());
                    }
                }
                let step = s.kind.reach() + 1;
                let gates = SIDES.map(|(dx, dy)| s.at.step(dx * step, dy * step));
                let ways = map.plan().roads.iter().flat_map(|r| [r[0], r[r.len() - 1]]).filter(|t| gates.contains(t)).count();
                if s.kind != SiteKind::City {
                    continue;
                }
                assert!(gates.iter().all(|t| map.passable(Domain::Land, *t)), "{:?}: a gate is shut", map.spec());
                let there = map.region(Domain::Land, gates[0].centre());
                assert!(ways > 0 || map.seats().iter().all(|a| Some(a.region) != there), "{:?}: no road to the City", map.spec());
                let field: Vec<Tile> = near(14)
                    .filter(|&(dx, dy)| dx * dx + dy * dy <= 14 * 14 && !s.kind.covers(dx, dy))
                    .map(|(dx, dy)| s.at.step(dx, dy))
                    .collect();
                let open = field.iter().filter(|t| map.passable(Domain::Land, **t) && map.tile(**t).slope < fx!("0.3")).count();
                let dry = field.iter().filter(|t| !map.is_water(**t)).count();
                assert!(open * 4 >= dry * 3 && open * 5 >= field.len() * 3, "{:?}: {open} of {dry} dry tiles round the City are level", map.spec());
            }
        }
    }
}

#[test]
fn men_sent_to_the_city_halt_before_it_on_their_own_side() {
    let map = generated(2, 1..=1).next().unwrap();
    let city = map.plan().sites.iter().find(|s| s.kind == SiteKind::City).unwrap().at.centre();
    for (dx, dy) in SIDES {
        let from = city.add(V2::new(Fx::from_num(dx * 40), Fx::from_num(dy * 40)));
        let before = city.add(V2::new(Fx::from_num(dx * 9), Fx::from_num(dy * 9)));
        assert!(dist(map.halt(from, city), before) < fx!("0.01"));
        assert_eq!(map.halt(city, from), from);
    }
}

/// Sight and the height of a hull are read from this.
#[test]
fn water_has_a_level_wherever_a_hull_floats_and_open_water_lies_flat() {
    let (mut sea, mut lake) = (0, 0);
    for map in generated(3, 1..=3) {
        for t in tiles(&map).filter(|t| map.passable(Domain::Sea, *t)) {
            let level = map.water(t.centre());
            assert!(level.is_some_and(|l| l > map.ground(t.centre())), "{:?}: no water at {t:?}", map.spec());
            let cover = map.tile(t).cover;
            let open = match cover {
                Biome::DeepWater | Biome::ShallowWater => &mut sea,
                Biome::Lake => &mut lake,
                _ => continue,
            };
            *open += 1;
            for (dx, dy) in SIDES {
                let next = t.step(dx, dy);
                if map.passable(Domain::Sea, next) && map.tile(next).cover == cover {
                    assert_eq!(map.water(next.centre()), level, "{:?}: a step in the water at {t:?}", map.spec());
                }
            }
        }
    }
    assert!(sea > 1000 && lake > 100, "{sea} tiles of sea, {lake} of lake");
}

#[test]
fn every_keep_has_open_ground_for_a_town_and_nothing_under_it() {
    for map in generated(4, 1..=6) {
        for (slot, seat) in map.seats().iter().enumerate() {
            let room = (-12..=12)
                .flat_map(|dy| (-12..=12).map(move |dx| seat.keep.step(dx, dy)))
                .filter(|t| map.buildable(*t) && map.region(Domain::Land, t.centre()) == Some(seat.region))
                .count();
            assert!(room >= 400, "{:?} seat {slot}: {room} of 625 tiles to build on", map.spec());
            let under = |n: &&NodeSeed| {
                let t = Tile::under(n.pos);
                (t.tx - seat.keep.tx).abs() <= 1 && (t.ty - seat.keep.ty).abs() <= 1
            };
            assert_eq!(map.nodes().iter().find(under), None, "{:?} seat {slot}", map.spec());
            let camp = |t: Tile| dist2(t.centre(), seat.keep.centre()) <= 64;
            assert!(map.nodes().iter().all(|n| !camp(Tile::under(n.pos))), "{:?} seat {slot}: a deposit in the camp", map.spec());
            for t in tiles(&map).filter(|t| camp(*t) && map.passable(Domain::Land, *t)) {
                let hides = matches!(map.tile(t).cover, Biome::Forest | Biome::Pine | Biome::OliveGrove | Biome::Scrub);
                assert!(!hides, "{:?} seat {slot}: growth in the camp at {t:?}", map.spec());
            }
            for other in &map.seats()[slot + 1..] {
                assert!(dist2(seat.keep.centre(), other.keep.centre()) >= fx!("2500"), "{:?}: towns collide", map.spec());
            }
        }
    }
}

#[test]
fn no_course_leads_from_one_water_to_another() {
    let mut astar = AStar::new();
    let mut tried = 0;
    for map in generated(4, 1..=6) {
        let open = |water: RegionId| tiles(&map).find(|t| map.region(Domain::Sea, t.centre()) == Some(water));
        let Some(sea) = map.main_sea() else { continue };
        let apart = tiles(&map).find(|t| map.region(Domain::Sea, t.centre()).is_some_and(|r| r != sea));
        let (Some(a), Some(b)) = (apart, open(sea)) else { continue };
        assert!(!map.connected(Domain::Sea, a.centre(), b.centre()));
        assert!(map.route(&mut astar, Domain::Sea, &|_| true, a.centre(), b.centre(), usize::MAX).is_empty());
        tried += 1;
    }
    assert!(tried > 0);
}

#[test]
fn a_route_never_leaves_its_domain() {
    let mut astar = AStar::new();
    for map in generated(2, 3..=4) {
        let (a, b) = (map.seats()[0].keep.centre(), map.seats()[1].keep.centre());
        let path = map.route(&mut astar, Domain::Land, &|_| true, a, b, usize::MAX);
        if !map.connected(Domain::Land, a, b) {
            assert!(path.is_empty());
            continue;
        }
        assert_eq!(path.last(), Some(&b), "{:?}", map.spec());
        let mut at = a;
        for p in path {
            assert!(map.segment_clear(Domain::Land, at, p), "{:?}: {at:?} to {p:?}", map.spec());
            at = p;
        }
    }
}

#[test]
fn every_island_seat_has_room_for_a_harbour() {
    let map = GameMap::generate(MapSpec { seed: 2, theatre: Theatre::Isles, players: 4 });
    for seat in map.seats() {
        // A town reaches 28 tiles from each building, so two steps out is in play.
        let site = Fresh(vec![seat.keep.centre()]);
        let fits = (-56..=56).any(|dy| {
            (-56..=56).any(|dx| {
                let at = seat.keep.step(dx, dy);
                matches!(check(&map, &site, BuildingKind::Harbour, at, 0), Ok(()) | Err(Fault::OutsideTown))
                    && berth(&map, BuildingKind::Harbour, at, 0)
                        .is_some_and(|w| covered(BuildingKind::Harbour, at, 0).all(|t| t != w))
                    && map.region(Domain::Land, at.centre()) == Some(seat.region)
            })
        });
        assert!(fits, "no harbour site on the shore of {seat:?}");
    }
}

#[test]
fn a_drawn_map_is_what_it_looks_like() {
    let map = GameMap::from_ascii(
        "1..#~~
         ...#~F
         .T.-~~
         ...#~~
         .C.#~~
         ...#.2",
    );
    let at = |x, y| Tile::new(x, y).centre();
    assert_eq!(map.size(), 6);
    assert_eq!(map.seats().len(), 2);
    assert_eq!(map.seats()[0].keep, Tile::new(0, 0));
    assert!(map.passable(Domain::Land, Tile::new(3, 2)) && !map.buildable(Tile::new(3, 2)));
    assert!(!map.passable(Domain::Land, Tile::new(3, 0)));
    assert!(map.connected(Domain::Sea, at(4, 0), at(5, 4)));
    assert!(!map.connected(Domain::Land, at(0, 0), at(5, 5)));
    assert!(!map.segment_clear(Domain::Land, at(2, 0), at(4, 5)));
    assert_eq!(map.plan().sites, [SiteSeed { kind: SiteKind::City, at: Tile::new(1, 4) }]);
    assert_eq!(map.nodes().len(), 2);
    assert!(map.water(at(5, 1)).is_some() && map.water(at(1, 1)).is_none());
}
