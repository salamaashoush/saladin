//! Writes a saved game of two great hosts about to meet in the open, for
//! timing the client under more men than a match usually fields.
//!
//! ```text
//! cargo run --release -p saladin-protocol --example throng_save -- <file> [men a side] [seed]
//! ```

use bevy_app::App;
use bevy_ecs::entity::Entity;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::raise_company;
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

const DEEP: i32 = 20;
const WIDE: i32 = 26;

/// The widest run of open ground between the seats.
fn field(map: &GameMap) -> Tile {
    let seats = map.seats();
    let middle = Tile { tx: (seats[0].keep.tx + seats[1].keep.tx) / 2, ty: (seats[0].keep.ty + seats[1].keep.ty) / 2 };
    let open = |at: Tile| {
        let around = (-DEEP..=DEEP).step_by(2).flat_map(|y| (-WIDE..=WIDE).step_by(2).map(move |x| at.step(x, y)));
        around.filter(|&t| map.buildable(t)).count()
    };
    let near = (-60..=60).step_by(6).flat_map(|y| (-60..=60).step_by(6).map(move |x| middle.step(x, y)));
    near.max_by_key(|&at| open(at)).expect("some tile")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file to write");
    let men = args.next().map_or(750, |v| v.parse::<usize>().expect("a number of men"));
    let seed = args.next().map_or(11, |v| v.parse::<u64>().expect("a seed"));

    let map = GameMap::generate(MapSpec { seed, theatre: Theatre::default(), players: 2 });
    let (spec, at) = (map.spec(), field(&map));
    let seat = |player: u64, name: &str, faction| SeatSetup { player, name: name.into(), faction, team: player as u8 - 1, control: Control::Human };
    let seats = vec![seat(1, "Salama", Faction::Ayyubid), seat(2, "Castellan", Faction::Crusader)];
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, C::Begin(MatchSetup { map: spec, rules: Rules::ALL, seats })));
    step(app.world_mut());

    let world = app.world_mut();
    let mut nodes = world.query::<(Entity, &Node)>();
    let inside = |t: Tile| (t.tx - at.tx).abs() < WIDE && (t.ty - at.ty).abs() < DEEP;
    let under: Vec<Entity> = nodes.iter(world).filter(|(_, n)| inside(Tile::under(n.at))).map(|(e, _)| e).collect();
    under.into_iter().for_each(|e| {
        world.despawn(e);
    });

    use CompanyKind as K;
    let mut placed = [0; 2];
    let mut orders = Vec::new();
    for (side, (player, kinds)) in [(1, [K::SpearGuard, K::SpearGuard, K::Archers, K::Mamluks]), (2, [K::Sergeants, K::Sergeants, K::Crossbows, K::Knights])]
        .into_iter()
        .enumerate()
    {
        let toward = if side == 0 { 1 } else { -1 };
        for n in 0.. {
            if placed[side] >= men {
                break;
            }
            let (row, column) = (n / 8, n % 8);
            let kind = kinds[row as usize % 4];
            let count = usize::from(company_def(kind).men);
            let spot = at.step((column * 2 - 7) * 3, toward * (4 + row * 3));
            let company = raise_company(world, player, kind, count, spot.centre(), if side == 0 { 12 } else { 4 });
            orders.push((player, company, at.step((column * 2 - 7) * 3, -toward * 4)));
            placed[side] += count;
        }
    }
    for (player, company, to) in orders {
        let intent = Intent::to(Task::Advance, to.centre());
        world.resource_mut::<CommandQueue>().0.push((player, C::Order { companies: vec![company], intent, queued: false }));
    }
    step(world);
    std::fs::write(&path, save::save(world)).expect("the file can be written");
    println!("{}", serde_json::json!({ "seed": seed, "keep": [at.tx, at.ty], "men": placed }));
}
