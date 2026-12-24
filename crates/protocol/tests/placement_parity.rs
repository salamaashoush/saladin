use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::TcpStream;
use std::time::Duration;

use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;
use serde_json::{Value, json};

fn at(x: i32, y: i32) -> V2 {
    V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"))
}

fn snapshot(wide: bool) -> PlacementSnapshot {
    let mut buildings = vec![PlacementBuilding {
        id: 10,
        owner: 1,
        kind: BuildingKind::Keep,
        pos: at(353, 25),
        state: BuildState::Complete,
    }];
    let walls = if wide {
        vec![(356, 28), (359, 28), (357, 27), (358, 27)]
    } else {
        vec![(356, 29), (358, 29), (357, 28)]
    };
    buildings.extend(
        walls
            .into_iter()
            .enumerate()
            .map(|(i, (x, y))| PlacementBuilding {
                id: 20 + i as u64,
                owner: 1,
                kind: BuildingKind::Wall,
                pos: at(x, y),
                state: BuildState::Complete,
            }),
    );
    PlacementSnapshot {
        seed: 1,
        owner: 1,
        keep_id: 10,
        stock: Stockpile {
            wood: 9000,
            stone: 9000,
            food: 9000,
            gold: 9000,
        },
        buildings,
        units: vec![PlacementUnit {
            id: 30,
            owner: 1,
            kind: UnitKind::Peasant,
            pos: at(357, if wide { 28 } else { 29 }),
            garrisoned: false,
        }],
        nodes: vec![],
    }
}

fn peer(snapshot: &PlacementSnapshot, reverse: bool, serve: bool) -> (App, u16) {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    let port = if serve {
        devctl::attach(&mut app, 0).unwrap()
    } else {
        0
    };
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig {
        seed: snapshot.seed,
    });
    app.world_mut().resource_mut::<NextEntityId>().0 = 1000;
    app.world_mut().spawn((
        GameId(900),
        MatchId(1),
        Player {
            player_id: 1,
            name: "Salama".into(),
            faction: Faction::Ayyubid,
            stock: snapshot.stock,
            color: 0,
            online: true,
            keep: snapshot.keep_id,
            defeated: false,
            slot: 0,
            tech_mask: 0,
            hunger: 0,
            food_credit: Fx::ZERO,
        },
    ));
    let mut buildings = snapshot.buildings.clone();
    if reverse {
        buildings.reverse();
    }
    for b in buildings {
        app.world_mut().spawn((
            GameId(b.id),
            Owner(b.owner),
            MatchId(1),
            Pos {
                pos: b.pos,
                facing: Fx::ZERO,
            },
            Building::new(b.kind, building_def(b.kind).max_hp, b.pos),
        ));
    }
    for u in &snapshot.units {
        app.world_mut().spawn((
            GameId(u.id),
            Owner(u.owner),
            MatchId(1),
            Pos {
                pos: u.pos,
                facing: Fx::ZERO,
            },
            Unit::new(u.kind, u.pos),
        ));
    }
    (app, port)
}

fn probe(app: &mut App, port: u16, request: Value) -> Value {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_millis(2)))
        .unwrap();
    writeln!(stream, "{request}").unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    for _ in 0..500 {
        app.update();
        match reader.read_line(&mut line) {
            Ok(_) if line.ends_with('\n') => return serde_json::from_str(&line).unwrap(),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => panic!("probe read failed: {e}"),
        }
    }
    panic!("probe did not reply");
}

fn save_bytes(app: &mut App) -> Vec<u8> {
    save::to_bytes(&save::snapshot(app.world_mut()))
}

#[test]
fn a_cutoff_probe_matches_the_command_without_changing_either_peer() {
    let source = snapshot(false);
    let (mut a, port) = peer(&source, false, true);
    let (mut b, _) = peer(&source, true, false);
    let pos = at(357, 30);
    let mut planner = PlacementContext::new(source);
    assert_eq!(
        planner.plan(BuildingKind::Tower, pos, 0).err(),
        Some(PlaceError::NoApproach)
    );
    let before = save_bytes(&mut a);
    let response = probe(
        &mut a,
        port,
        json!({
            "id": 1, "query": "probe", "player": 1, "kind": "Tower", "pos": [357.5, 30.5],
        }),
    );
    assert_eq!(response["results"][0]["error"], "NoApproach");
    assert_eq!(
        save_bytes(&mut a),
        before,
        "a dry-run probe changed simulation state"
    );
    let command = PlayerCommand::Build {
        player_id: 1,
        kind: BuildingKind::Tower,
        pos,
        facing: 0,
        builders: vec![],
    };
    a.world_mut()
        .resource_mut::<CommandQueue>()
        .0
        .push(command.clone());
    b.world_mut().resource_mut::<CommandQueue>().0.push(command);
    for tick in 1..=120 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "tick {tick}"
        );
        if tick == 1 {
            assert_eq!(
                a.world().resource::<CommandFeedback>().0,
                vec![(1, PlaceError::NoApproach)]
            );
        }
    }
}

#[test]
fn wall_probes_and_commands_share_the_evolving_accepted_prefix() {
    let source = snapshot(true);
    let (mut a, port) = peer(&source, false, true);
    let (mut b, _) = peer(&source, true, false);
    let tiles = vec![(357, 29), (358, 29)];
    let mut planner = PlacementContext::new(source);
    let planned = planner.wall_plan(&tiles);
    assert!(planned[0].is_ok());
    assert_eq!(planned[1].as_ref().err(), Some(&PlaceError::NoApproach));
    let before = save_bytes(&mut a);
    let response = probe(
        &mut a,
        port,
        json!({
            "id": 1, "query": "probe", "player": 1, "kind": "Wall", "tiles": tiles,
        }),
    );
    assert_eq!(response["results"][0]["ok"], true);
    assert_eq!(response["results"][1]["error"], "NoApproach");
    assert_eq!(save_bytes(&mut a), before);
    let command = PlayerCommand::PlaceWall {
        player_id: 1,
        tiles,
        builders: vec![],
    };
    a.world_mut()
        .resource_mut::<CommandQueue>()
        .0
        .push(command.clone());
    b.world_mut().resource_mut::<CommandQueue>().0.push(command);
    for tick in 1..=120 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "tick {tick}"
        );
    }
    let world = a.world_mut();
    let mut query = world.query::<(&Building, &Pos)>();
    let walls: Vec<_> = query
        .iter(world)
        .filter(|(b, _)| b.kind == BuildingKind::Wall)
        .map(|(_, p)| p.pos)
        .collect();
    assert_eq!(walls.len(), 5);
    assert!(walls.contains(&at(357, 29)));
    assert!(!walls.contains(&at(358, 29)));
}
