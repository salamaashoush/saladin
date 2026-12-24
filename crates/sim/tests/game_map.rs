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

struct Fresh(Vec<V2>);

impl Site for Fresh {
    fn piece(&self, _: Tile) -> Option<(BuildingKind, bool)> {
        None
    }
    fn deposit(&self, _: Tile) -> bool {
        false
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
        let sea = map.main_sea();
        for a in map.seats() {
            for b in map.seats().iter().filter(|b| b.region != a.region) {
                let shore = |region: RegionId| {
                    (0..map.size()).any(|ty| {
                        (0..map.size()).any(|tx| {
                            let t = Tile::new(tx, ty);
                            map.region(Domain::Land, t.centre()) == Some(region)
                                && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                                    let w = t.step(dx, dy);
                                    sea.is_some() && map.region(Domain::Sea, w.centre()) == sea
                                })
                        })
                    })
                };
                assert!(shore(a.region) && shore(b.region), "{:?}: {a:?} cannot meet {b:?}", map.spec());
            }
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

#[test]
fn every_map_has_its_contested_places_on_walkable_ground() {
    for players in [2, 4, 8] {
        for map in generated(players, 1..=6) {
            let count = |k| map.plan().sites.iter().filter(|s| s.kind == k).count();
            assert_eq!(count(SiteKind::City), 1, "{:?}", map.spec());
            assert!(count(SiteKind::Village) >= usize::from(players), "{:?}: {:?}", map.spec(), map.plan().sites);
            assert!(count(SiteKind::Well) >= 1 && count(SiteKind::Khan) >= 1, "{:?}", map.spec());
            for s in &map.plan().sites {
                assert!(map.seats().iter().any(|a| map.region(Domain::Land, s.at.centre()) == Some(a.region)));
            }
        }
    }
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
