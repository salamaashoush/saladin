use bevy_app::prelude::*;
use bevy_ecs::prelude::Component;
use saladin_protocol::*;
use saladin_sim::{
    BuildingKind, Faction, Fx, GatherState, ResourceType, Stockpile, UnitKind, V2, WORLD_SIZE,
    building_def, fx, is_passable,
};

#[derive(Component)]
struct DistinctArchetype;

fn center(x: i32, y: i32) -> V2 {
    V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"))
}

fn harvest_world(seed: u64, origin: (i32, i32), reverse: bool) -> App {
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
            keep: 10,
            defeated: false,
            slot: 0,
            tech_mask: 0,
            hunger: 0,
            food_credit: saladin_sim::ZERO,
        },
    ));
    let (x, y) = origin;
    let keep = center(x + 1, y + 1);
    world.spawn((
        GameId(10),
        Owner(1),
        MatchId(1),
        Pos { pos: keep, facing: Fx::ZERO },
        Building::new(BuildingKind::Keep, building_def(BuildingKind::Keep).max_hp, keep),
    ));
    let node = center(x + 4, y + 1);
    world.spawn((
        GameId(20),
        MatchId(1),
        Pos { pos: node, facing: Fx::ZERO },
        ResourceNode::deposit(ResourceType::Wood, 8),
    ));
    for id in if reverse { [31, 30] } else { [30, 31] } {
        let at = V2::new(node.x, node.y + if id == 30 { fx!("0.3") } else { fx!("-0.3") });
        let unit = (
            GameId(id),
            Owner(1),
            MatchId(1),
            Pos { pos: at, facing: Fx::ZERO },
            Unit {
                gather_state: GatherState::Harvesting,
                target_node: 20,
                harvest_timer: fx!("10"),
                ..Unit::new(UnitKind::Peasant, at)
            },
        );
        if id == 30 {
            world.spawn((unit, DistinctArchetype));
        } else {
            world.spawn(unit);
        }
    }
    app
}

fn balances(app: &mut App) -> (Vec<(u64, i32)>, Stockpile) {
    let world = app.world_mut();
    let mut units = world.query::<(&GameId, &Unit)>();
    let mut loads: Vec<_> = units.iter(world).map(|(g, u)| (g.0, u.carrying)).collect();
    loads.sort_unstable();
    let mut players = world.query::<&Player>();
    let stock = players.iter(world).find(|p| p.player_id == 1).unwrap().stock;
    (loads, stock)
}

#[test]
fn contested_harvest_agrees_across_entity_and_archetype_order() {
    let seed = 1;
    let origin = (8..WORLD_SIZE - 8)
        .flat_map(|y| (8..WORLD_SIZE - 8).map(move |x| (x, y)))
        .find(|&(x, y)| (0..7).all(|dx| (0..7).all(|dy| is_passable(seed, x + dx, y + dy))))
        .expect("a connected clearing for gathering and depositing");
    let (mut a, mut b) = (harvest_world(seed, origin, false), harvest_world(seed, origin, true));
    for tick in 1..=160 {
        step(a.world_mut());
        step(b.world_mut());
        let first = balances(&mut a);
        let second = balances(&mut b);
        assert_eq!(first, second, "harvest allocation or deposited stock diverged at tick {tick}");
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "simulation diverged at tick {tick}"
        );
        if tick == 4 {
            assert_eq!(
                first.0,
                vec![(30, 8), (31, 0)],
                "the lowest GameId receives the final load"
            );
        }
    }
    assert_eq!(balances(&mut a).1.wood, 8, "the allocated load must reach the stockpile");
}
