//! Writes a saved game of two fleets off a rival's harbour. `scripts/seafight.py`
//! takes it up in the client and fights it out.
//!
//! ```text
//! cargo run --release -p saladin-protocol --example sea_save -- <file> [seed]
//! ```
//! Prints a line of JSON saying where everything stands.

use bevy_app::App;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece};
use saladin_protocol::*;
use saladin_sim::formation::HEADING_DIRS;
use saladin_sim::map::Domain;
use saladin_sim::*;
use std::sync::Arc;

const FOE: u64 = 2;

/// The quay nearest a Keep, and the way out to sea from it.
fn quay(map: &GameMap, keep: Tile) -> Option<(Tile, V2, V2)> {
    let near = (-27..=27).flat_map(|y| (-27..=27).map(move |x| (x, y)));
    let mut spots: Vec<(i32, Tile)> = near.map(|(x, y)| (x * x + y * y, keep.step(x, y))).collect();
    spots.sort_unstable();
    spots.into_iter().find_map(|(_, at)| {
        if !placement::covered(BuildingKind::Harbour, at, 0).all(|t| map.contains(t) && map.buildable(t)) {
            return None;
        }
        let berth = placement::berth(map, BuildingKind::Harbour, at, 0)?.centre();
        let out = HEADING_DIRS.into_iter().find(|d| {
            let open = |n: i32, side: i32| {
                let p = berth.add(d.scale(Fx::from_num(n))).add(V2::new(-d.y, d.x).scale(Fx::from_num(side)));
                map.passable(Domain::Sea, Tile::under(p))
            };
            (2..34).all(|n| (-9..=9).step_by(3).all(|side| n < 9 && side != 0 || open(n, side)))
        })?;
        Some((at, berth, out))
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file to write");
    let first = args.next().map_or(1, |v| v.parse::<u64>().expect("a number"));
    let (map, (at, berth, out)) = (first..first + 60)
        .find_map(|seed| {
            let map = GameMap::generate(MapSpec { seed, theatre: Theatre::Isles, players: 2 });
            let quay = quay(&map, map.seats()[1].keep)?;
            Some((map, quay))
        })
        .expect("some isle with an open roadstead");
    let spec = map.spec();
    let seat = |player: u64, name: &str, faction| SeatSetup { player, name: name.into(), faction, team: player as u8 - 1, control: Control::Human };
    let seats = vec![seat(1, "Salama", Faction::Crusader), seat(FOE, "Emir", Faction::Ayyubid)];
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, C::Begin(MatchSetup { map: spec, rules: Rules::ALL, seats })));
    step(app.world_mut());

    let across = V2::new(-out.y, out.x);
    let sea = |far: i32, side: i32| berth.add(out.scale(Fx::from_num(far))).add(across.scale(Fx::from_num(side)));
    let dir = HEADING_DIRS.iter().position(|d| *d == out).expect("one of the headings") as u8;
    let world = app.world_mut();
    let harbour = raise_piece(world, FOE, BuildingKind::Harbour, at, 0, 1);
    use CompanyKind as K;
    let mut ship = |player: u64, kind: K, far: i32, side: i32, heading: u8| (format!("{kind:?}"), raise_company(world, player, kind, 1, sea(far, side), heading));
    let back = (dir + 8) % 16;
    let ours = [
        ship(1, K::Galley, 28, -6, back),
        ship(1, K::RoundShip, 30, 0, back),
        ship(1, K::Galley, 28, 6, back),
        ship(1, K::Barge, 33, 4, back),
    ];
    let theirs = [
        ship(FOE, K::Galley, 11, -5, dir),
        ship(FOE, K::FireGalley, 10, 0, dir),
        ship(FOE, K::Galley, 11, 5, dir),
        ship(FOE, K::Barge, 4, 0, dir),
    ];
    let foot = raise_company(world, FOE, K::Archers, 16, at.step(1, -2).centre(), dir);
    for _ in 0..20 {
        step(app.world_mut());
    }
    std::fs::write(&path, save::save(app.world_mut())).expect("the file can be written");
    let xy = |p: V2| [p.x.to_num::<f64>(), p.y.to_num::<f64>()];
    println!(
        "{}",
        serde_json::json!({ "seed": spec.seed, "harbour": harbour, "quay": xy(berth), "middle": xy(sea(19, 0)), "ours": ours, "theirs": theirs, "foot": foot })
    );
}
