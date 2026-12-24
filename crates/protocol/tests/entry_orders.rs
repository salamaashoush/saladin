use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::{BuildingKind, Faction, Fx, Stockpile, UnitKind, V2, WORLD_SIZE,
    building_def, compose_seed, dist, fx, is_passable, is_sailable};

fn point(x: i32, y: i32) -> V2 {
    V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"))
}

fn world(seed: u64, reverse: bool, host: V2, traveler: V2, transport: bool) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin); app.finish(); app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed });
    app.world_mut().spawn((GameId(900), MatchId(1), Player {
        player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid,
        stock: Stockpile { wood: 1000, stone: 1000, food: 1000, gold: 1000 }, color: 0,
        online: true, keep: if transport { 0 } else { 10 }, defeated: false, slot: 0,
        tech_mask: 0, hunger: 0, food_credit: Fx::ZERO,
    }));
    for is_host in if reverse { [false, true] } else { [true, false] } {
        if is_host {
            let mut entity = app.world_mut().spawn((GameId(10), Owner(1), MatchId(1), Pos { pos: host, facing: Fx::ZERO }));
            if transport { entity.insert(Unit::new(UnitKind::Barge, host)); }
            else { entity.insert(Building::new(BuildingKind::Keep, building_def(BuildingKind::Keep).max_hp, host)); }
        } else {
            app.world_mut().spawn((GameId(20), Owner(1), MatchId(1), Pos { pos: traveler, facing: Fx::ZERO },
                Unit::new(UnitKind::Archer, traveler)));
        }
    }
    app
}

fn read(app: &mut App, id: u64) -> (Unit, V2) {
    let world = app.world_mut();
    world.query::<(&GameId, &Unit, &Pos)>().iter(world).find(|(g, _, _)| g.0 == id)
        .map(|(_, u, p)| (u.clone(), p.pos)).unwrap()
}

fn command(app: &mut App, command: PlayerCommand) {
    app.world_mut().resource_mut::<CommandQueue>().0.push(command);
}

fn step_pair(a: &mut App, b: &mut App) {
    step(a.world_mut()); step(b.world_mut());
    assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0,
        "entry orders depend on entity insertion order");
}

fn open_town(seed: u64) -> (V2, V2) {
    for y in 12..WORLD_SIZE - 20 {
        for x in 12..WORLD_SIZE - 20 {
            if (0..18).all(|dx| (0..9).all(|dy| is_passable(seed, x + dx, y + dy))) {
                return (point(x + 3, y + 4), point(x + 15, y + 4));
            }
        }
    }
    panic!("a connected approach to the keep");
}

fn boarding_shore(seed: u64) -> (V2, V2) {
    (8..WORLD_SIZE - 16).find_map(|y| (8..WORLD_SIZE - 16).find_map(|x| {
        (is_sailable(seed, x, y) && (1..=12).all(|dx| is_passable(seed, x + dx, y)))
            .then_some((point(x, y), point(x + 12, y)))
    })).expect("a shore with a connected inland approach")
}

#[test]
fn a_distant_garrison_order_walks_to_the_host_before_entering() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let (mut a, mut b) = (world(seed, false, host, from, false), world(seed, true, host, from, false));
    for app in [&mut a, &mut b] {
        command(app, PlayerCommand::Garrison { player_id: 1, unit: 20, building: 10 });
    }
    step_pair(&mut a, &mut b);
    assert_eq!(read(&mut a, 20).0.garrisoned_in, 0, "a distant click teleported the soldier into shelter");
    assert!(dist(read(&mut a, 20).1, from) < fx!("1"));
    for _ in 0..1000 {
        step_pair(&mut a, &mut b);
        if read(&mut a, 20).0.garrisoned_in == 10 { break; }
    }
    assert_eq!(read(&mut a, 20).0.garrisoned_in, 10, "the approach never completed");
    assert_eq!(read(&mut a, 20).1, host, "sheltered soldiers must occupy their host's position");
}

#[test]
fn a_distant_boarding_order_walks_to_the_shore_and_boards() {
    let seed = compose_seed(4, 0);
    let (host, from) = boarding_shore(seed);
    let (mut a, mut b) = (world(seed, false, host, from, true), world(seed, true, host, from, true));
    for app in [&mut a, &mut b] {
        command(app, PlayerCommand::Embark { player_id: 1, units: vec![20], boat: 10 });
    }
    step_pair(&mut a, &mut b);
    assert_eq!(read(&mut a, 20).0.garrisoned_in, 0);
    for _ in 0..1000 {
        step_pair(&mut a, &mut b);
        let (unit, pos) = read(&mut a, 20);
        if unit.garrisoned_in == 10 { break; }
        assert!(is_passable(seed, pos.x.to_num(), pos.y.to_num()), "boarding walked through water");
    }
    assert_eq!(read(&mut a, 20).0.garrisoned_in, 10, "the distant boarding order was discarded");
    assert_eq!(read(&mut a, 20).1, host);
}

#[test]
fn a_saved_approach_resumes_with_identical_entry_timing() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let mut original = world(seed, false, host, from, false);
    command(&mut original, PlayerCommand::Garrison { player_id: 1, unit: 20, building: 10 });
    for _ in 0..20 { step(original.world_mut()); }
    assert_eq!(read(&mut original, 20).0.garrisoned_in, 0);
    assert_eq!(original.world_mut().query::<&EnterTarget>().iter(original.world()).count(), 1);
    let bytes = save::to_bytes(&save::snapshot(original.world_mut()));
    let mut restored = world(seed, true, host, from, false);
    save::restore(restored.world_mut(), save::from_bytes(&bytes).unwrap());
    for _ in 0..1000 {
        step_pair(&mut original, &mut restored);
        if read(&mut original, 20).0.garrisoned_in == 10 { break; }
    }
    assert_eq!(read(&mut restored, 20).0.garrisoned_in, 10);
}

#[test]
fn a_new_move_cancels_the_entry_instead_of_being_overwritten() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let (mut a, mut b) = (world(seed, false, host, from, false), world(seed, true, host, from, false));
    for app in [&mut a, &mut b] { command(app, PlayerCommand::Garrison { player_id: 1, unit: 20, building: 10 }); }
    for _ in 0..4 { step_pair(&mut a, &mut b); }
    let destination = V2::new(from.x, from.y + Fx::from_num(2));
    for app in [&mut a, &mut b] { command(app, PlayerCommand::Move { player_id: 1, unit: 20, target: destination }); }
    for _ in 0..200 {
        step_pair(&mut a, &mut b);
        assert_eq!(read(&mut a, 20).0.garrisoned_in, 0);
    }
    assert!(dist(read(&mut a, 20).1, destination) < fx!("0.5"));
    assert_eq!(a.world_mut().query::<&EnterTarget>().iter(a.world()).count(), 0);
}

#[test]
fn reserved_places_do_not_overbook_a_house() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let mut app = world(seed, false, host, from, false);
    let def = building_def(BuildingKind::House);
    *app.world_mut().query::<&mut Building>().single_mut(app.world_mut()).unwrap() = Building::new(BuildingKind::House, def.max_hp, host);
    for id in 21..24 {
        app.world_mut().spawn((GameId(id), Owner(1), MatchId(1), Pos { pos: from, facing: Fx::ZERO }, Unit::new(UnitKind::Archer, from)));
    }
    for unit in 20..24 { command(&mut app, PlayerCommand::Garrison { player_id: 1, unit, building: 10 }); }
    step(app.world_mut());
    assert_eq!(app.world_mut().query::<&EnterTarget>().iter(app.world()).count(), 3);
    for _ in 0..1000 { step(app.world_mut()); }
    for id in 20..23 { assert_eq!(read(&mut app, id).0.garrisoned_in, 10); }
    assert_eq!(read(&mut app, 23).0.garrisoned_in, 0);
}

#[test]
fn demolishing_the_destination_stops_its_approaching_garrison() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let mut app = world(seed, false, host, from, false);
    let def = building_def(BuildingKind::Tower);
    *app.world_mut().query::<&mut Building>().single_mut(app.world_mut()).unwrap() = Building::new(BuildingKind::Tower, def.max_hp, host);
    command(&mut app, PlayerCommand::Garrison { player_id: 1, unit: 20, building: 10 });
    for _ in 0..4 { step(app.world_mut()); }
    let before = read(&mut app, 20).1;
    command(&mut app, PlayerCommand::Demolish { player_id: 1, building: 10 });
    for _ in 0..20 { step(app.world_mut()); }
    assert_eq!(read(&mut app, 20).1, before);
    assert_eq!(app.world_mut().query::<&EnterTarget>().iter(app.world()).count(), 0);
}

#[test]
fn a_worker_can_take_refuge_in_a_house_without_losing_the_carried_load() {
    let seed = compose_seed(11, 1);
    let (host, from) = open_town(seed);
    let mut app = world(seed, false, host, from, false);
    let def = building_def(BuildingKind::House);
    *app.world_mut().query::<&mut Building>().single_mut(app.world_mut()).unwrap() = Building::new(BuildingKind::House, def.max_hp, host);
    *app.world_mut().query::<&mut Unit>().single_mut(app.world_mut()).unwrap() = Unit {
        carrying: 7, carry_type: saladin_sim::ResourceType::Wood, ..Unit::new(UnitKind::Peasant, from)
    };
    command(&mut app, PlayerCommand::Garrison { player_id: 1, unit: 20, building: 10 });
    for _ in 0..1000 {
        step(app.world_mut());
        if read(&mut app, 20).0.garrisoned_in == 10 { break; }
    }
    assert_eq!(read(&mut app, 20).0.garrisoned_in, 10, "houses advertise shelter for peasants");
    assert_eq!(read(&mut app, 20).0.carrying, 7);
    command(&mut app, PlayerCommand::Ungarrison { player_id: 1, building: 10 });
    step(app.world_mut());
    let (worker, at) = read(&mut app, 20);
    assert_eq!(worker.garrisoned_in, 0);
    assert_eq!(worker.carrying, 7);
    assert!(is_passable(seed, at.x.to_num(), at.y.to_num()));
}

#[test]
fn an_invalid_repair_target_does_not_discard_a_valid_boarding_order() {
    let seed = compose_seed(4, 0);
    let (host, from) = boarding_shore(seed);
    let mut app = world(seed, false, host, from, true);
    for (id, mut unit) in app.world_mut().query::<(&GameId, &mut Unit)>().iter_mut(app.world_mut()) {
        if id.0 == 20 { *unit = Unit::new(UnitKind::Peasant, from); }
    }
    command(&mut app, PlayerCommand::Embark { player_id: 1, units: vec![20], boat: 10 });
    step(app.world_mut());
    assert_eq!(app.world_mut().query::<&EnterTarget>().iter(app.world()).count(), 1);
    command(&mut app, PlayerCommand::Repair { player_id: 1, unit: 20, building: 10 });
    step(app.world_mut());
    assert_eq!(app.world_mut().query::<&EnterTarget>().iter(app.world()).count(), 1,
        "an owned boat is not a construction site");
}
