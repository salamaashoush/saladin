use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::{AiDifficulty, Faction};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn wait(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "the relay never reached the expected state");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn world() -> App {
    let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed: 1 });
    scatter_world_nodes(app.world_mut(), 1);
    app
}

#[test]
fn surviving_peers_initialize_the_frozen_roster_without_the_host_submitting() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string(); drop(listener);
    spawn_host_relay(&addr).unwrap();
    let mut host = TcpTransport::connect(&addr, "Salama", JoinIntent::CreateRoom).unwrap();
    wait(|| host.lobby().room_code.is_some());
    let code = host.lobby().room_code.unwrap();
    let host_id = host.lobby().you;
    let mut left = TcpTransport::connect(&addr, "Opponent one", JoinIntent::JoinRoom { code: code.clone() }).unwrap();
    wait(|| left.lobby().you != 0);
    let mut right = TcpTransport::connect(&addr, "Opponent two", JoinIntent::JoinRoom { code }).unwrap();
    wait(|| right.lobby().you != 0);
    host.add_ai(AiDifficulty::Hard, Faction::Crusader);
    host.set_ready(true); left.set_ready(true); right.set_ready(true);
    wait(|| host.lobby().players.len() == 4 && host.lobby().all_ready());
    host.request_start();
    wait(|| left.lobby().started && right.lobby().started);
    let ai_id = left.lobby().players.iter().find(|p| p.is_ai).unwrap().id;
    drop(host);
    let (mut a, mut b) = (world(), world());
    let (mut da, mut db) = (LockstepDriver::new(left.lobby().you, 2), LockstepDriver::new(right.lobby().you, 5));
    let (mut ah, mut bh) = (BTreeMap::new(), BTreeMap::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    while da.tick < 200 || db.tick < 200 {
        assert!(Instant::now() < deadline, "a departed host blocked bootstrap");
        if da.tick < 200 && da.advance(a.world_mut(), &mut left) { ah.insert(da.tick, a.world().resource::<StateHash>().0); }
        if db.tick < 200 && db.advance(b.world_mut(), &mut right) { bh.insert(db.tick, b.world().resource::<StateHash>().0); }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ah.len(), 200); assert_eq!(ah, bh, "survivors disagreed on a simulation tick");
    for app in [&mut a, &mut b] {
        let world = app.world_mut();
        let mut q = world.query::<&Player>();
        let mut players: Vec<_> = q.iter(world).map(|p| (p.player_id, p.slot)).collect();
        players.sort_unstable();
        assert_eq!(players, [(host_id, 0), (left.lobby().you, 1), (right.lobby().you, 2), (ai_id, 3)]);
        let mut q = world.query::<(&Player, &Bot)>();
        let bots: Vec<_> = q.iter(world).map(|(p, b)| (p.player_id, b.host)).collect();
        assert_eq!(bots, [(ai_id, host_id)]);
    }
    assert!(left.batch(0).is_none() && right.batch(0).is_none(), "bootstrap remained in client history");
}
