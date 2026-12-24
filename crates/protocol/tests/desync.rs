use bevy_app::App;
use saladin_protocol::*;
use saladin_protocol::net::{HASH_INTERVAL, MAX_INPUT_DELAY};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

struct Peer {
    app: App,
    driver: LockstepDriver,
    transport: Option<TcpTransport>,
    hashes: BTreeMap<u64, u64>,
}

impl Peer {
    fn advance(&mut self) -> bool {
        let advanced = self.driver.advance(self.app.world_mut(), self.transport.as_mut().unwrap());
        if advanced { self.hashes.insert(self.driver.tick, self.app.world().resource::<StateHash>().0); }
        advanced
    }

    fn perturb_stock(&mut self) {
        let world = self.app.world_mut();
        let mut query = world.query::<&mut Player>();
        query.iter_mut(world).next().unwrap().stock.wood += 1;
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "network condition never completed");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn pair(delay: u64) -> (Peer, Peer) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string(); drop(listener);
    spawn_host_relay(&addr).unwrap();
    let mut left = TcpTransport::connect(&addr, "Salama", JoinIntent::Direct).unwrap();
    until(|| left.lobby().you != 0);
    let mut right = TcpTransport::connect(&addr, "Opponent", JoinIntent::Direct).unwrap();
    until(|| right.lobby().you != 0 && left.lobby().players.len() == 2);
    left.set_ready(true); right.set_ready(true);
    until(|| left.lobby().all_ready());
    left.request_start(); until(|| left.lobby().started && right.lobby().started);
    let peer = |transport: TcpTransport| {
        let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().insert_resource(WorldConfig { seed: 1 });
        scatter_world_nodes(app.world_mut(), 1);
        Peer { app, driver: LockstepDriver::new(transport.lobby().you, delay), transport: Some(transport), hashes: BTreeMap::new() }
    };
    (peer(left), peer(right))
}

#[test]
fn matching_tcp_checkpoints_tolerate_a_peer_sixty_ticks_behind() {
    let (mut a, mut b) = pair(MAX_INPUT_DELAY);
    b.advance();
    until(|| { a.advance(); a.driver.tick >= 60 });
    assert!(b.driver.tick <= 1);
    assert!(!a.driver.is_halted());
    until(|| {
        if a.driver.tick < 200 { a.advance(); }
        if b.driver.tick < 200 { b.advance(); }
        assert!(!a.driver.is_halted() && !b.driver.is_halted());
        a.driver.tick == 200 && b.driver.tick == 200
    });
    assert_eq!(a.hashes.len(), 200); assert_eq!(a.hashes, b.hashes);
    assert!(a.transport.as_mut().unwrap().batch(0).is_none());
    assert!(b.transport.as_mut().unwrap().batch(0).is_none());
}

#[test]
fn a_tcp_hash_mismatch_stops_every_peer_before_further_steps() {
    let (mut a, mut b) = pair(3);
    until(|| { a.advance(); b.advance(); a.driver.tick >= 10 && b.driver.tick >= 10 });
    a.perturb_stock();
    until(|| { a.advance(); b.advance(); a.driver.is_halted() && b.driver.is_halted() });
    assert_eq!(a.driver.failure(), b.driver.failure());
    let Some(NetFailure::Sync(SyncFailure::Mismatch { completed_tick, reports })) = a.driver.failure() else { panic!("mismatch was not reported"); };
    assert_eq!(*completed_tick, HASH_INTERVAL);
    assert_eq!(reports.len(), 2); assert_ne!(reports[0].1, reports[1].1);
    for peer in [&mut a, &mut b] {
        let tick = peer.app.world().resource::<Tick>().0;
        let hash = peer.app.world().resource::<StateHash>().0;
        for _ in 0..10 { assert!(!peer.advance()); }
        assert_eq!(peer.app.world().resource::<Tick>().0, tick);
        assert_eq!(peer.app.world().resource::<StateHash>().0, hash);
        let events = peer.transport.as_mut().unwrap().take_events();
        assert_eq!(events.iter().filter(|e| matches!(e, NetEvent::Fatal(_))).count(), 1);
    }
}

#[test]
fn a_departed_tcp_peers_report_still_exposes_a_mismatch() {
    let (mut a, mut b) = pair(MAX_INPUT_DELAY);
    b.advance(); until(|| { a.advance(); a.driver.tick == HASH_INTERVAL });
    let departed = a.driver.local_player;
    drop(a.transport.take());
    until(|| { b.advance(); b.driver.tick >= 10 });
    b.perturb_stock();
    until(|| { b.advance(); b.driver.is_halted() });
    let Some(NetFailure::Sync(SyncFailure::Mismatch { completed_tick, reports })) = b.driver.failure() else { panic!("the accepted report disappeared"); };
    assert_eq!(*completed_tick, HASH_INTERVAL);
    assert!(reports.iter().any(|(id, _)| *id == departed));
}

#[test]
fn a_departure_does_not_leave_matching_verification_waiting_forever() {
    let (mut a, mut b) = pair(MAX_INPUT_DELAY);
    b.advance(); until(|| { a.advance(); a.driver.tick == HASH_INTERVAL });
    drop(a.transport.take());
    until(|| { b.advance(); assert!(!b.driver.is_halted()); b.driver.tick >= 120 });
    assert_eq!(a.hashes[&HASH_INTERVAL], b.hashes[&HASH_INTERVAL]);
}

#[test]
fn tcp_reports_missing_checkpoints_instead_of_discarding_evidence() {
    let (mut a, mut b) = pair(3);
    let (ai, bi) = (a.driver.local_player, b.driver.local_player);
    let (left, right) = (a.transport.as_mut().unwrap(), b.transport.as_mut().unwrap());
    let bound = HASH_INTERVAL + MAX_INPUT_DELAY;
    for tick in 0..bound {
        left.submit(tick, ai, vec![]); right.submit(tick, bi, vec![]);
        let (mut got_left, mut got_right) = (false, false);
        until(|| {
            got_left |= left.batch(tick).is_some(); got_right |= right.batch(tick).is_some();
            assert!(left.failure().is_none() && right.failure().is_none());
            got_left && got_right
        });
    }
    left.submit(bound, ai, vec![]); right.submit(bound, bi, vec![]);
    until(|| left.failure().is_some() && right.failure().is_some());
    assert_eq!(left.failure(), right.failure());
    assert!(matches!(left.failure(), Some(NetFailure::Sync(SyncFailure::MissingReports { completed_tick: HASH_INTERVAL, .. }))));
    assert!(left.batch(bound).is_none() && right.batch(bound).is_none());
}

#[test]
fn a_closed_relay_is_a_persistent_fatal_event_not_an_unexplained_stall() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (close, waiting) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        waiting.recv().unwrap();
        socket.shutdown(std::net::Shutdown::Both).unwrap();
    });
    let mut transport = TcpTransport::connect(&addr, "Salama", JoinIntent::Direct).unwrap();
    close.send(()).unwrap();
    server.join().unwrap(); until(|| transport.failure().is_some());
    let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
    let mut driver = LockstepDriver::new(1, 3);
    for _ in 0..10 { assert!(!driver.advance(app.world_mut(), &mut transport)); }
    assert_eq!(driver.tick, 0); assert_eq!(app.world().resource::<Tick>().0, 0);
    assert!(matches!(driver.failure(), Some(NetFailure::Disconnected(_))));
    assert!(matches!(transport.take_events().as_slice(), [NetEvent::Fatal(NetFailure::Disconnected(_))]));
}
