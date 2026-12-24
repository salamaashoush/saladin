//! Writes a saved game an hour into a war: a walled town with men on its walls
//! and a field army before the gate, and the player's host drawn up to meet
//! them. `scripts/battle.py` takes it up in the client and fights it out.
//!
//! ```text
//! cargo run --release -p saladin-protocol --example castle_save -- <file> [seed] [ticks]
//! ```
//! Prints a line of JSON saying where everything stands. Without a seed it
//! takes the first map with room for a castle and a battlefield.

use bevy_app::App;
use bevy_ecs::entity::Entity;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece, spawn_settler};
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

const HALF: i32 = 11;
/// Tiles from the Keep to where the two armies will meet.
const FIELD: i32 = 27;
const LORD: u64 = 2;

fn put(app: &mut App, kind: BuildingKind, at: Tile, facing: u8) -> Option<u64> {
    let world = app.world_mut();
    let map = world.resource::<Map>();
    let clear = placement::covered(kind, at, facing)
        .all(|t| map.buildable(t) && world.resource::<Works>().cell(t).is_none());
    clear.then(|| raise_piece(world, LORD, kind, at, facing, 1))
}

/// The castle; returns the gate and the wall that looks on the field.
fn castle(app: &mut App, keep: Tile) -> (Option<u64>, Vec<(i32, u64)>) {
    let at = |x: i32, y: i32| keep.step(x, y);
    let gate = put(app, BuildingKind::Gatehouse, at(0, HALF), 0);
    for (x, y) in [(-HALF, -HALF), (HALF - 1, -HALF), (-HALF, HALF - 1), (HALF - 1, HALF - 1)] {
        put(app, BuildingKind::Tower, at(x, y), 0);
    }
    let mut front = Vec::new();
    for n in -HALF..=HALF {
        for (x, y) in [(n, HALF), (n, -HALF), (HALF, n), (-HALF, n)] {
            let wall = put(app, BuildingKind::Wall, at(x, y), 0);
            if y == HALF {
                front.extend(wall.map(|id| (x, id)));
            }
        }
    }
    for x in [-5, 6] {
        put(app, BuildingKind::Stair, at(x, HALF - 1), 2);
    }
    let town = [
        (BuildingKind::Mill, -7, -6),
        (BuildingKind::Bakery, -7, -2),
        (BuildingKind::Smithy, 5, -6),
        (BuildingKind::House, 5, -2),
        (BuildingKind::House, 5, 1),
        (BuildingKind::House, 5, 5),
        (BuildingKind::Store, -7, 2),
        (BuildingKind::Well, -4, 6),
        (BuildingKind::Shrine, -2, -8),
    ];
    for (kind, x, y) in town {
        put(app, kind, at(x, y), 0);
    }
    (gate, front)
}

fn laid(seed: u64) -> GameMap {
    GameMap::generate(MapSpec { seed, theatre: Theatre::default(), players: 2 })
}

/// How much of the ground the castle and the armies need can be stood on. A
/// castle whose ring cannot close has none.
fn room(map: &GameMap) -> usize {
    let keep = map.seats()[1].keep;
    let mut ring = (-HALF..=HALF).flat_map(|n| [(n, HALF), (n, -HALF), (HALF, n), (-HALF, n)]);
    if !ring.all(|(x, y)| map.buildable(keep.step(x, y))) {
        return 0;
    }
    let ground = (-HALF - 1..=FIELD + 24).flat_map(|y| (-13..=13).map(move |x| (x, y)));
    ground.filter(|&(x, y)| map.buildable(keep.step(x, y))).count()
}

fn clear_ground(app: &mut App, keep: Tile) {
    let world = app.world_mut();
    let field = |t: Tile| (t.tx - keep.tx).abs() < 16 && (HALF..FIELD + 24).contains(&(t.ty - keep.ty));
    let mut nodes = world.query::<(Entity, &Node)>();
    let under: Vec<Entity> = nodes
        .iter(world)
        .filter(|(_, n)| field(Tile::under(n.at)) || world.resource::<Works>().cell(Tile::under(n.at)).is_some())
        .map(|(e, _)| e)
        .collect();
    under.into_iter().for_each(|e| {
        world.despawn(e);
    });
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file to write");
    let mut number = || args.next().map(|v| v.parse::<u64>().expect("a number"));
    let all = 27 * (HALF + FIELD + 26) as usize;
    let seed = number().unwrap_or_else(|| {
        (1..200).find(|&s| room(&laid(s)) * 100 >= all * 92).expect("some map has room for a castle and a field")
    });
    let ticks = number().unwrap_or(500);

    let map = laid(seed);
    let spec = map.spec();
    let seat = |player: u64, name: &str, faction| SeatSetup {
        player,
        name: name.into(),
        faction,
        team: player as u8 - 1,
        control: Control::Human,
    };
    let seats = vec![seat(1, "Salama", Faction::Ayyubid), seat(LORD, "Castellan", Faction::Crusader)];
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    let tell = |app: &mut App, player: u64, command: C| {
        app.world_mut().resource_mut::<CommandQueue>().0.push((player, command));
    };
    tell(&mut app, 0, C::Begin(MatchSetup { map: spec, rules: Rules::ALL, seats }));
    step(app.world_mut());

    let keep = app.world().resource::<Map>().seats()[1].keep;
    let (gate, front) = castle(&mut app, keep);
    clear_ground(&mut app, keep);
    let near = |x: i32, y: i32| keep.step(x, y).centre();
    let world = app.world_mut();
    let mut company = |player: u64, kind: CompanyKind, x: i32, y: i32| {
        let facing = if player == LORD { 4 } else { 12 };
        raise_company(world, player, kind, usize::from(company_def(kind).men), near(x, y), facing)
    };
    use CompanyKind as K;
    let mut host = Vec::new();
    for (kind, x, y) in [
        (K::SpearGuard, -6, 0),
        (K::SpearGuard, 0, 0),
        (K::SpearGuard, 6, 0),
        (K::Archers, -3, 3),
        (K::Archers, 4, 3),
        (K::Mamluks, -11, 1),
        (K::Mamluks, 11, 1),
        (K::Naffatun, 0, 5),
        (K::Ram, -2, 7),
        (K::Mangonel, 4, 7),
        (K::SpearGuard, -9, 11),
        (K::SpearGuard, -3, 11),
        (K::SpearGuard, 3, 11),
        (K::SpearGuard, 9, 11),
        (K::Archers, -5, 14),
        (K::Archers, 4, 14),
        (K::Mangonel, 9, 8),
    ] {
        host.push((format!("{kind:?}"), company(1, kind, x, FIELD + 10 + y)));
    }
    let field: Vec<(String, u64)> = [(K::Sergeants, -4, 0), (K::Sergeants, 3, 0), (K::Crossbows, 0, -3), (K::Knights, 9, -1)]
        .into_iter()
        .map(|(kind, x, y)| (format!("{kind:?}"), company(LORD, kind, x, FIELD - 7 + y)))
        .collect();
    let bows = [company(LORD, K::Crossbows, -5, 7), company(LORD, K::Crossbows, 6, 7)];
    let guard = company(LORD, K::Sergeants, 0, 5);
    for n in 0..14 {
        spawn_settler(world, LORD, near(n % 7 - 3, 3 + n / 7));
    }
    for (player, goods) in [
        (1, [(Good::Wood, 700), (Good::Stone, 300), (Good::Food, 900), (Good::Gold, 300)]),
        (LORD, [(Good::Wood, 900), (Good::Stone, 900), (Good::Grain, 60), (Good::Food, 900)]),
    ] {
        let lord = world.resource::<GameIndex>().get(player).expect("a lord");
        world.get_mut::<Treasury>(lord).expect("a lord has goods").0 = Goods::of(&goods);
    }
    let post = |x: i32| front.iter().min_by_key(|(at, _)| (at - x).abs()).map(|w| w.1);
    for (bows, x) in bows.into_iter().zip([-5, 6]) {
        if let Some(subject) = post(x) {
            let intent = Intent { subject, ..Intent::to(Task::Occupy, V2::ZERO) };
            tell(&mut app, LORD, C::Order { companies: vec![bows], intent, queued: false });
        }
    }
    for _ in 0..ticks {
        step(app.world_mut());
    }
    std::fs::write(&path, save::save(app.world_mut())).expect("the file can be written");
    let say = serde_json::json!({
        "seed": seed, "tick": app.world().resource::<Tick>().0,
        "keep": [keep.tx, keep.ty], "half": HALF, "field": FIELD,
        "gate": gate, "wall": front, "host": host, "army": field, "bows": bows, "guard": guard,
    });
    println!("{say}");
}
