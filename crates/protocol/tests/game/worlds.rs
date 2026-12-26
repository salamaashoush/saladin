//! The systems of the game on ground as it is really laid.

use crate::common::*;
use bevy_app::App;
use bevy_ecs::entity::Entity;
use saladin_sim::labour::Calling;
use saladin_protocol::*;
use saladin_sim::placement::{self, berth, check};
use saladin_sim::*;

fn lay(seed: u64, theatre: Theatre, players: u8) -> App {
    let map = GameMap::generate(MapSpec { seed, theatre, players });
    begun(map, (1..=u64::from(players)).map(|p| seat(p, p as u8 - 1)).collect())
}

fn map(app: &App) -> std::sync::Arc<GameMap> {
    app.world().resource::<Map>().0.clone()
}

struct Alone(Vec<V2>);

impl placement::Site for Alone {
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

/// Every place round a keep that takes this building, the nearest first.
fn places(map: &GameMap, keep: Tile, kind: BuildingKind) -> Vec<Tile> {
    let site = Alone(vec![keep.centre()]);
    let mut out: Vec<Tile> = (-40..=40)
        .flat_map(|dy| (-40..=40).map(move |dx| keep.step(dx, dy)))
        .filter(|t| (t.tx - keep.tx).abs() > 6 || (t.ty - keep.ty).abs() > 6)
        .filter(|t| map.connected(Domain::Land, t.centre(), keep.centre()) && check(map, &site, kind, *t, 0).is_ok())
        .collect();
    out.sort_by_key(|t| (dist2(t.centre(), keep.centre()), *t));
    out
}

#[test]
fn companies_march_to_the_city_and_to_the_enemy_in_every_theatre() {
    for (seed, &theatre) in (31..).zip(Theatre::ALL) {
        let mut app = lay(seed, theatre, 2);
        disarm(&mut app, 2);
        let map = map(&app);
        let home = map.seats()[0].keep.centre();
        let city = map.plan().sites.iter().find(|s| s.kind == SiteKind::City).unwrap().at;
        let goals = [(city, fx!("14")), (map.seats()[1].keep.step(0, 9), fx!("4"))];
        for (goal, close) in goals {
            let id = raise(&mut app, 1, CompanyKind::Sergeants, (map.seats()[0].keep.tx, map.seats()[0].keep.ty + 6), 0);
            let there = map.nearest_open(Domain::Land, goal.centre(), 9).unwrap();
            let open = map.connected(Domain::Land, home, there);
            let intent = Intent::to(Task::March, goal.centre());
            let went = ask(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
            assert_eq!(went.is_ok(), open, "{theatre:?} {seed}: {went:?}");
            if !open {
                continue;
            }
            let near = |app: &App| dist(part::<Route>(app, id).anchor, goal.centre()) < close;
            let mut left = 9000;
            while !near(&app) && left > 0 {
                tick(&mut app, 50);
                left -= 50;
            }
            assert!(near(&app), "{theatre:?} {seed}: still {} from {goal:?}", dist(part::<Route>(&app, id).anchor, goal.centre()));
        }
    }
}

#[test]
fn a_barge_from_the_harbour_lands_men_on_the_city_isle() {
    for seed in [2, 5, 9] {
        let mut app = lay(seed, Theatre::Isles, 2);
        let map = map(&app);
        let keep = map.seats()[0].keep;
        let city = map.plan().sites.iter().find(|s| s.kind == SiteKind::City).unwrap().at;
        let there = map.region(Domain::Land, map.nearest_open(Domain::Land, city.centre(), 9).unwrap()).unwrap();
        assert_ne!(Some(there), map.region(Domain::Land, keep.centre()), "seed {seed}: the city needs no barge");

        let quay = places(&map, keep, BuildingKind::Harbour)[0];
        build(&mut app, 1, BuildingKind::Harbour, (quay.tx, quay.ty), 0);
        let water = berth(&map, BuildingKind::Harbour, quay, 0).unwrap();
        let hull = setup::raise_company(app.world_mut(), 1, CompanyKind::Barge, 1, water.centre(), 0);
        let foot = raise(&mut app, 1, CompanyKind::Sergeants, (keep.tx, keep.ty + 6), 0);
        let aboard = |app: &App| commands::men_of(app.world(), foot).iter().filter(|m| app.world().get::<Housed>(m.1).is_some()).count();
        let intent = Intent { subject: hull, ..Intent::to(Task::Occupy, water.centre()) };
        assert_eq!(ask(&mut app, 1, PlayerCommand::Order { companies: vec![foot], intent, queued: false }), Ok(()), "seed {seed}");
        for _ in 0..60 {
            if aboard(&app) < 12 {
                tick(&mut app, 50);
            }
        }
        assert_eq!(aboard(&app), 12, "seed {seed}: men left on the quay");

        let sea = map.main_sea();
        let around = (-60..=60).flat_map(|dy| (-60..=60).map(move |dx| city.step(dx, dy)));
        let (beach, off) = around
            .filter(|t| map.region(Domain::Land, t.centre()) == Some(there))
            .flat_map(|t| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dy)| (t, t.step(dx, dy))))
            .filter(|(_, w)| map.region(Domain::Sea, w.centre()) == sea)
            .min_by_key(|(t, w)| (dist2(t.centre(), city.centre()), *t, *w))
            .unwrap();
        send(&mut app, 1, &[hull], Task::March, (off.tx, off.ty));
        let mut left = 6000;
        while dist(men(&app, hull)[0].1, off.centre()) > fx!("1.5") && left > 0 {
            tick(&mut app, 50);
            left -= 50;
        }
        assert_eq!(ask(&mut app, 1, PlayerCommand::Unload { host: hull, to: beach.centre() }), Ok(()), "seed {seed}");
        tick(&mut app, 200);
        assert_eq!(aboard(&app), 0, "seed {seed}");
        for (_, at) in men(&app, foot) {
            assert_eq!(map.region(Domain::Land, at), Some(there), "seed {seed}: landed at {at:?}");
        }
    }
}

#[test]
fn an_island_town_can_live_by_its_boats() {
    for seed in [2, 5, 9] {
        let mut app = lay(seed, Theatre::Isles, 4);
        let map = map(&app);
        for (slot, s) in map.seats().iter().enumerate() {
            let shoals = |t: &Tile| map.nodes().iter().filter(|n| n.kind == NodeKind::Fish && dist(n.pos, t.centre()) <= saladin_sim::fishing::REACH).count();
            let sites = places(&map, s.keep, BuildingKind::Fishery);
            assert!(!sites.is_empty(), "seed {seed} seat {slot}: no shore to fish from");
            let best = sites.iter().map(shoals).max().unwrap();
            assert!(best >= 2, "seed {seed} seat {slot}: {best} shoals off the best of {} sites", sites.len());
        }
        let at = *places(&map, map.seats()[0].keep, BuildingKind::Fishery).iter().max_by_key(|t| (map.nodes().iter().filter(|n| n.kind == NodeKind::Fish && dist(n.pos, t.centre()) <= saladin_sim::fishing::REACH).count(), std::cmp::Reverse(**t))).unwrap();
        let work = build(&mut app, 1, BuildingKind::Fishery, (at.tx, at.ty), 0);
        // Those who already hunt go on with their herd until it is gone.
        let w = app.world_mut();
        let hunter = w.query::<(&GameId, &Owner, &Settler)>().iter(w).find(|h| h.1.0 == 1 && h.2.calling == Calling::Farming).unwrap().0.0;
        assert_eq!(ask(&mut app, 1, PlayerCommand::Assign { settlers: vec![hunter], work }), Ok(()), "seed {seed}");
        let fish = |app: &mut App| app.world_mut().query::<&Node>().iter(app.world()).filter(|n| n.kind == NodeKind::Fish).map(|n| n.left).sum::<i32>();
        let before = fish(&mut app);
        tick(&mut app, 2400);
        assert!(fish(&mut app) < before, "seed {seed}: nobody took a fish");
    }
}

#[test]
fn a_khan_on_real_ground_is_joined_to_its_lord_and_sends_him_camels() {
    for (seed, &theatre) in (41..).zip(Theatre::ALL) {
        let mut app = lay(seed, theatre, 2);
        let map = map(&app);
        let keep = map.seats()[0].keep.centre();
        let w = app.world_mut();
        let mut sites = w.query::<(Entity, &saladin_protocol::Site)>();
        let khans = sites.iter(w).filter(|(_, s)| s.kind == SiteKind::Khan);
        let (e, khan) = khans.map(|(e, s)| (dist2(s.at.centre(), keep), e, *s)).min_by_key(|k| (k.0, k.1)).map(|k| (k.1, k.2)).unwrap();
        assert!(!map.passable(Domain::Land, khan.at) && map.connected(Domain::Land, khan.at.centre(), keep), "{theatre:?} {seed}");
        w.get_mut::<Owner>(e).unwrap().0 = 1;
        let mut home = 0;
        for _ in 0..6000 {
            step(app.world_mut());
            home += app.world().resource::<Chronicle>().0.iter().filter(|e| matches!(e, Event::CaravanHome { owner: 1, .. })).count();
        }
        assert!(home > 0, "{theatre:?} {seed}: no caravan came from {:?} to {:?}", khan.at, map.seats()[0].keep);
    }
}
