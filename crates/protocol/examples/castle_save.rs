//! Writes a saved game with a finished castle under attack, for looking at in
//! the client: a thick wall with men on it, towers, a gate, a town at work, and
//! a besieger with a ram.
//!
//! ```text
//! cargo run -p saladin-protocol --example castle_save -- <file> [ticks] [seed]
//! ```

use bevy_app::App;
use bevy_ecs::entity::Entity;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece, spawn_settler};
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

const HALF: i32 = 11;

fn put(app: &mut App, kind: BuildingKind, at: Tile, facing: u8, level: u8) -> Option<u64> {
    let world = app.world_mut();
    let map = world.resource::<Map>();
    let clear = placement::covered(kind, at, facing)
        .all(|t| map.buildable(t) && world.resource::<Works>().cell(t).is_none());
    clear.then(|| raise_piece(world, 1, kind, at, facing, level))
}

fn castle(app: &mut App, keep: Tile) -> Vec<u64> {
    let at = |x: i32, y: i32| keep.step(x, y);
    put(app, BuildingKind::Gatehouse, at(0, HALF), 0, 1);
    for (x, y) in [(-HALF, -HALF), (HALF - 1, -HALF), (-HALF, HALF - 1), (HALF - 1, HALF - 1)] {
        put(app, BuildingKind::Tower, at(x, y), 0, 1);
    }
    let mut walls = Vec::new();
    for depth in 0..3 {
        let h = HALF - depth;
        for n in -h..=h {
            for (x, y) in [(n, h), (n, -h), (h, n), (-h, n)] {
                // The passage behind the gate, and a stair up either side.
                if y > 0 && y < HALF && (0..2).contains(&x) {
                    continue;
                }
                let wall = put(app, BuildingKind::Wall, at(x, y), 0, 1);
                if y == HALF && depth == 0 {
                    walls.extend(wall);
                }
            }
        }
    }
    for x in [-5, 6] {
        put(app, BuildingKind::Stair, at(x, HALF - 3), 2, 1);
    }
    let town = [
        (BuildingKind::Mill, -7, -6),
        (BuildingKind::Bakery, -7, -2),
        (BuildingKind::Smithy, 5, -6),
        (BuildingKind::House, 5, -2),
        (BuildingKind::House, 5, 1),
        (BuildingKind::Store, -7, 2),
        (BuildingKind::Shrine, -2, -8),
    ];
    for (kind, x, y) in town {
        put(app, kind, at(x, y), 0, 1);
    }
    walls
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file to write");
    let mut number = |or: u64| args.next().map_or(or, |v| v.parse().expect("a number"));
    let (ticks, seed) = (number(400), number(3));

    let spec = MapSpec { seed, theatre: Theatre::default(), players: 2 };
    let seat = |player: u64, name: &str, faction| SeatSetup {
        player,
        name: name.into(),
        faction,
        team: player as u8 - 1,
        control: Control::Human,
    };
    let seats = vec![seat(1, "Salama", Faction::Ayyubid), seat(2, "Besieger", Faction::Crusader)];
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(GameMap::generate(spec))));
    let tell = |app: &mut App, player: u64, command: C| {
        app.world_mut().resource_mut::<CommandQueue>().0.push((player, command));
    };
    tell(&mut app, 0, C::Begin(MatchSetup { map: spec, rules: Rules::ALL, seats }));
    step(app.world_mut());

    let keep = app.world().resource::<Map>().seats()[0].keep;
    let walls = castle(&mut app, keep);
    let world = app.world_mut();
    let mut nodes = world.query::<(Entity, &Node)>();
    let under: Vec<Entity> = nodes
        .iter(world)
        .filter(|(_, n)| world.resource::<Works>().cell(Tile::under(n.at)).is_some())
        .map(|(e, _)| e)
        .collect();
    for e in under {
        world.despawn(e);
    }
    let near = |x: i32, y: i32| keep.step(x, y).centre();
    let bows: Vec<u64> = [-6, 6]
        .into_iter()
        .map(|x| raise_company(world, 1, CompanyKind::Archers, 12, near(x, 5), 4))
        .collect();
    let guard = raise_company(world, 1, CompanyKind::SpearGuard, 12, near(0, 5), 4);
    (0..10).for_each(|n| {
        spawn_settler(world, 1, near(n % 5 - 2, 3 + n / 5));
    });
    let foes = [
        (CompanyKind::Sergeants, 16, -7, HALF + 12),
        (CompanyKind::Sergeants, 16, 7, HALF + 12),
        (CompanyKind::Crossbows, 12, 0, HALF + 16),
        (CompanyKind::Ram, 1, 1, HALF + 10),
    ];
    let foes: Vec<u64> =
        foes.into_iter().map(|(kind, men, x, y)| raise_company(world, 2, kind, men, near(x, y), 12)).collect();
    let goods = Goods::of(&[(Good::Wood, 900), (Good::Stone, 900), (Good::Grain, 60), (Good::Iron, 40), (Good::Food, 900)]);
    let mut stock = world.resource::<GameIndex>().get(1).and_then(|e| world.get_mut::<Treasury>(e)).expect("a lord");
    stock.0 = goods;

    let on = |task, subject| Intent { subject, ..Intent::to(task, V2::ZERO) };
    for (company, wall) in bows.iter().copied().zip([walls[walls.len() / 4], walls[walls.len() * 3 / 4]]) {
        tell(&mut app, 1, C::Order { companies: vec![company], intent: on(Task::Occupy, wall), queued: false });
    }
    let hold = Intent { facing: Some(4), ..Intent::to(Task::Hold, near(0, 6)) };
    tell(&mut app, 1, C::Order { companies: vec![guard], intent: hold, queued: false });
    for _ in 0..ticks / 2 {
        step(app.world_mut());
    }
    tell(&mut app, 2, C::Order { companies: foes, intent: on(Task::Attack, walls[walls.len() / 2]), queued: false });
    for _ in 0..ticks / 2 {
        step(app.world_mut());
    }
    // Set on the wall by hand, each man over his own stretch of it.
    let row: Vec<V2> = (2..HALF - 1).flat_map(|x| [near(-x, HALF), near(x + 1, HALF)]).collect();
    let world = app.world_mut();
    let mut men = world.query::<(&Member, &mut Body)>();
    let archers = men.iter_mut(world).filter(|(m, _)| bows.contains(&m.0));
    for ((_, mut body), at) in archers.zip(row) {
        *body = Body { pos: at, heading: 4, layer: Layer::Walkway, ..*body };
    }
    std::fs::write(&path, save::save(app.world_mut())).expect("the file can be written");
    println!("{path} at tick {}, keep at {keep:?}", app.world().resource::<Tick>().0);
}
