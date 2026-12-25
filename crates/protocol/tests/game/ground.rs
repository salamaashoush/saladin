//! Where bodies may be, and how quickly they answer. `common::tick` asks every
//! invariant on every tick, "nobody stands off his ground" among them.

use crate::common::*;
use saladin_protocol::*;
use saladin_sim::*;

#[test]
fn men_step_off_on_the_very_tick_the_order_applies() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    let before = men(&app, id);
    ask(&mut app, 1, march(vec![id], 30, 30)).unwrap();
    let after = men(&app, id);
    let moved = before.iter().zip(&after).filter(|(a, b)| a.1 != b.1).count();
    assert!(moved * 2 > before.len(), "only {moved} of {} moved", before.len());
}

#[test]
fn a_march_ends_with_every_man_in_his_place() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    let intent = Intent { facing: Some(4), ..Intent::to(Task::March, Tile::new(30, 28).centre()) };
    ask(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false }).unwrap();
    tick(&mut app, 600);
    let route = get::<Route>(app.world(), id).unwrap().clone();
    assert!(route.arrived && route.heading == 4);
    let c = get::<Company>(app.world(), id).unwrap().clone();
    let o = get::<Orders>(app.world(), id).unwrap().now;
    let all = men(&app, id);
    for (slot, (man, pos)) in all.iter().enumerate() {
        let pitch = battle_line::pitch(c.kind);
        let place = battle_line::slot_at(route.anchor, 4, o.shape, slot as i32, all.len() as i32, o.files, pitch);
        assert!(dist(*pos, place) < fx!("0.2"), "{man} is {} from his place", dist(*pos, place));
    }
}

#[test]
fn a_new_order_replaces_a_hopeless_one_at_once() {
    // Rock on two sides of the second seat, the map's edge on the third, and a wall
    // built by hand across the way in from the south.
    let (size, rock) = (32, 18);
    let mut rows = vec![vec!['.'; size]; size];
    rows[rock][rock..].fill('#');
    rows[rock..size - 1].iter_mut().for_each(|row| row[rock] = '#');
    rows[5][5] = '1';
    rows[25][25] = '2';
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let mut app = drawn(&art.join("\n"));
    let id = companies(&mut app, 1)[0];
    for x in rock..size {
        saladin_protocol::setup::raise_piece(app.world_mut(), 2, BuildingKind::Wall, Tile::new(x as i32, size as i32 - 1), 0, 1);
    }
    ask(&mut app, 1, march(vec![id], 20, 20)).unwrap();
    tick(&mut app, 5);
    let before = men(&app, id);
    ask(&mut app, 1, march(vec![id], 5, 22)).unwrap();
    assert_ne!(before, men(&app, id), "the company waited out the failed search");
}

#[test]
fn a_wall_turns_a_march_and_nobody_walks_through_it() {
    let mut app = field();
    for y in 0..40 {
        saladin_protocol::setup::raise_piece(app.world_mut(), 2, BuildingKind::Wall, Tile::new(25, y), 0, 1);
    }
    let id = companies(&mut app, 1)[0];
    ask(&mut app, 1, march(vec![id], 35, 10)).unwrap();
    let mut south = Fx::ZERO;
    for _ in 0..1600 {
        tick(&mut app, 1);
        for (man, p) in men(&app, id) {
            assert!(app.world().resource::<Works>().cell(Tile::under(p)).is_none(), "{man} is in the wall at {p:?}");
            south = south.max(p.y);
        }
    }
    assert!(south > Fx::from_num(40), "they never went round");
    assert!(get::<Route>(app.world(), id).unwrap().arrived);
    assert!(men(&app, id).iter().all(|(_, p)| p.x > Fx::from_num(26)));
}

#[test]
fn a_friendly_gate_lets_its_own_through_and_nobody_else() {
    for (owner, passes) in [(1, true), (2, false)] {
        let mut app = field();
        let gate = placement::astride(BuildingKind::Gatehouse, Tile::new(25, 20), 1);
        saladin_protocol::setup::raise_piece(app.world_mut(), owner, BuildingKind::Gatehouse, gate, 1, 1);
        for at in (0..60).map(|y| Tile::new(25, y)) {
            if app.world().resource::<Works>().cell(at).is_none() {
                saladin_protocol::setup::raise_piece(app.world_mut(), owner, BuildingKind::Wall, at, 0, 1);
            }
        }
        let e = app.world_mut().query_filtered::<bevy_ecs::entity::Entity, bevy_ecs::query::With<Gate>>().single(app.world()).unwrap();
        app.world_mut().get_mut::<Gate>(e).unwrap().open = owner == 1;
        Works::rebuild(app.world_mut());
        let id = companies(&mut app, 1)[0];
        ask(&mut app, 1, march(vec![id], 35, 20)).unwrap();
        tick(&mut app, 1200);
        let over = men(&app, id).iter().filter(|(_, p)| p.x > Fx::from_num(26)).count();
        assert_eq!(over > 0, passes, "gate of player {owner}: {over} went through");
    }
}

#[test]
fn hulls_keep_to_the_water_and_men_to_the_shore() {
    let mut app = drawn(
        "................
         .1..............
         ................
         ................
         ~~~~~~~~~~......
         ~~~~~~~~~~......
         ~~~~####~~~~~~~~
         ~~~~####~~~~~~~~
         ~~~~~~~~~~~~~~~~
         ~~~~~~~~~~~~~~~~
         ................
         ................
         ............2...
         ................
         ................
         ................",
    );
    disarm(&mut app, 2);
    let hull = saladin_protocol::setup::raise_company(
        app.world_mut(), 1, CompanyKind::Barge, 1, Tile::new(1, 5).centre(), 0,
    );
    let foot = companies(&mut app, 1)[0];
    // Every corner of the map, whatever lies there, for both of them.
    for (x, y) in [(15, 8), (14, 2), (0, 0), (6, 6), (12, 13), (3, 9), (15, 15), (9, 4)] {
        for id in [hull, foot] {
            give(&mut app, 1, march(vec![id], x, y));
        }
        tick(&mut app, 160);
    }
    ask(&mut app, 1, march(vec![hull], 15, 8)).unwrap();
    tick(&mut app, 400);
    let short = dist(men(&app, hull)[0].1, V2::new(Fx::from_num(15), Fx::from_num(8)));
    assert!(short < fx!("0.2"), "the hull stopped {short} short, behind the headland");
}

#[test]
fn a_body_shoved_toward_the_water_stays_ashore() {
    let mut app = drawn("..1...~~\n......~~\n......~~\n......~~\n......~~\n......~~\n......~~\n.....2~~");
    let id = companies(&mut app, 1)[0];
    // A route the ground does not carry, as drift or a bug might leave behind.
    let e = entity(app.world(), id).unwrap();
    let order = get::<Orders>(app.world(), id).unwrap().now;
    let anchor = Tile::new(3, 4).centre();
    let points = vec![Spot::ground(anchor), Spot::ground(Tile::new(7, 4).centre())];
    *app.world_mut().get_mut::<Route>(e).unwrap() =
        Route { order: Some(order), anchor, points, next: 1, ..Route::default() };
    tick(&mut app, 200);
}

#[test]
fn a_whole_army_crosses_generated_ground() {
    for theatre in [Theatre::Outremer, Theatre::Taurus] {
        let map = GameMap::generate(MapSpec { seed: 3, theatre, players: 2 });
        let goal = map.seats()[1].keep.step(0, 9).centre();
        let reachable = map.connected(Domain::Land, map.seats()[0].keep.centre(), goal);
        let mut app = begun(map, vec![seat(1, 0), seat(2, 1)]);
        let first = companies(&mut app, 1)[0];
        let home = get::<Route>(app.world(), first).unwrap().anchor;
        for kind in [CompanyKind::Knights, CompanyKind::Crossbows, CompanyKind::Mangonel] {
            let men = usize::from(company_def(kind).men);
            saladin_protocol::setup::raise_company(app.world_mut(), 1, kind, men, home, 0);
        }
        let ids = companies(&mut app, 1);
        let intent = Intent::to(Task::March, goal);
        let went = ask(&mut app, 1, PlayerCommand::Order { companies: ids.clone(), intent, queued: false });
        assert_eq!(went.is_ok(), reachable, "{theatre:?}");
        tick(&mut app, 1500);
        for id in ids {
            let moved = dist(get::<Route>(app.world(), id).unwrap().anchor, home);
            assert!(!reachable || moved > Fx::from_num(30), "{theatre:?}: {id} moved only {moved}");
        }
    }
}
