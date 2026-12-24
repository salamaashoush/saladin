use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::{
    BuildingKind, Faction, Fx, GatherState, ResourceType, Stockpile, UnitKind, V2, WORLD_SIZE,
    building_def, compose_seed, dist2, footprint_tiles, is_buildable_tile, is_passable,
    is_sailable, node_reachable,
};

fn at(x: i32, y: i32) -> V2 {
    V2::new(Fx::from_num(x), Fx::from_num(y))
}

fn store_site(seed: u64, pos: V2) -> bool {
    footprint_tiles(building_def(BuildingKind::Storehouse).footprint, pos.x, pos.y)
        .iter()
        .all(|t| is_buildable_tile(seed, t.tx, t.ty))
}

fn strait(seed: u64) -> (V2, V2, V2) {
    for y in 16..WORLD_SIZE - 16 {
        for x in 16..WORLD_SIZE - 16 {
            if !is_passable(seed, x, y) {
                continue;
            }
            let carrier = at(x, y);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let far = at(x - dx * 12, y - dy * 12);
                if !store_site(seed, far)
                    || !(0..=14).all(|d| is_passable(seed, x - dx * d, y - dy * d))
                {
                    continue;
                }
                for gap in 4..=9 {
                    let near = at(x + dx * gap, y + dy * gap);
                    if store_site(seed, near)
                        && !node_reachable(seed, carrier, near)
                        && (1..gap).any(|d| is_sailable(seed, x + dx * d, y + dy * d))
                    {
                        return (carrier, near, far);
                    }
                }
            }
        }
    }
    panic!("seed {seed} has no strait beside a usable hauling corridor");
}

fn world(seed: u64, carrier: V2, depots: &[(u64, V2)], reverse: bool) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    world.insert_resource(WorldConfig { seed });
    world.spawn((
        GameId(901),
        MatchId(1),
        Player {
            player_id: 1,
            name: "Salama".into(),
            faction: Faction::Ayyubid,
            stock: Stockpile { food: 100, ..Stockpile::default() },
            color: 0,
            online: true,
            keep: 0,
            defeated: false,
            slot: 0,
            tech_mask: 0,
            hunger: 0,
            food_credit: saladin_sim::ZERO,
        },
    ));
    let mut order = depots.to_vec();
    if reverse {
        order.reverse();
    }
    for (id, pos) in order {
        world.spawn((
            GameId(id),
            Owner(1),
            MatchId(1),
            Pos { pos, facing: Fx::ZERO },
            Building::new(
                BuildingKind::Storehouse,
                building_def(BuildingKind::Storehouse).max_hp,
                pos,
            ),
        ));
    }
    world.spawn((
        GameId(30),
        Owner(1),
        MatchId(1),
        Pos { pos: carrier, facing: Fx::ZERO },
        Unit {
            carrying: 8,
            carry_type: ResourceType::Wood,
            gather_state: GatherState::ToStockpile,
            ..Unit::new(UnitKind::Peasant, carrier)
        },
    ));
    app
}

fn deposited(app: &mut App) -> i32 {
    let world = app.world_mut();
    let mut q = world.query::<&Player>();
    q.iter(world).find(|p| p.player_id == 1).unwrap().stock.wood
}

fn run_peers(a: &mut App, b: &mut App) {
    for tick in 1..=400 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(deposited(a), deposited(b), "deposits diverged at tick {tick}");
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "depot selection diverged at tick {tick}"
        );
    }
    for app in [a, b] {
        assert_eq!(deposited(app), 8, "the carrier must bank the load at a reachable store");
        let world = app.world_mut();
        let mut q = world.query::<&Unit>();
        assert_eq!(q.iter(world).next().unwrap().carrying, 0);
    }
}

#[test]
fn a_nearer_depot_across_water_does_not_strand_a_loaded_walker() {
    let seed = compose_seed(1, 3);
    let (carrier, near, far) = strait(seed);
    assert!(dist2(carrier, near) < dist2(carrier, far));
    assert!(!node_reachable(seed, carrier, near));
    assert!(node_reachable(seed, carrier, far));
    let depots = [(10, near), (11, far)];
    let (mut a, mut b) =
        (world(seed, carrier, &depots, false), world(seed, carrier, &depots, true));
    run_peers(&mut a, &mut b);
}

#[test]
fn equidistant_depots_are_chosen_by_game_id() {
    let seed = 1;
    let (x, y) = (16..WORLD_SIZE - 16)
        .flat_map(|y| (16..WORLD_SIZE - 16).map(move |x| (x, y)))
        .find(|&(x, y)| (-5..=5).all(|dx| (-2..=2).all(|dy| is_passable(seed, x + dx, y + dy))))
        .expect("a connected clearing for two equidistant depots");
    let carrier = at(x, y);
    let depots = [(10, at(x - 4, y)), (11, at(x + 4, y))];
    assert_eq!(dist2(carrier, depots[0].1), dist2(carrier, depots[1].1));
    let (mut a, mut b) =
        (world(seed, carrier, &depots, false), world(seed, carrier, &depots, true));
    run_peers(&mut a, &mut b);
    for app in [&mut a, &mut b] {
        let world = app.world_mut();
        let mut q = world.query::<(&Pos, &Unit)>();
        let pos = q.iter(world).next().unwrap().0.pos;
        assert!(
            dist2(pos, depots[0].1) < dist2(pos, depots[1].1),
            "the lower GameId must win the distance tie"
        );
    }
}
