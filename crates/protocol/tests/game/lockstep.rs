//! Many machines, one match.

use crate::common::*;
use saladin_protocol::net::{HASH_INTERVAL, NetFailure};
use saladin_protocol::net_msg::Msg;
use saladin_protocol::*;
use saladin_sim::*;
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ground() -> Arc<GameMap> {
    let mut rows = vec![vec!['.'; 48]; 48];
    (rows[8][8], rows[38][38], rows[8][38]) = ('1', '2', '3');
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    Arc::new(GameMap::from_ascii(&art.join("\n")))
}

/// Something different from each player at odd moments.
fn whim(app: &mut bevy_app::App, player: u64, t: u64) -> Option<PlayerCommand> {
    let ids = companies(app, player);
    let first = *ids.first()?;
    Some(match (t + player * 7) % 60 {
        5 => march(ids, 10 + (t % 23) as i32, 12 + (t % 19) as i32),
        20 => PlayerCommand::Split { company: first, men: 3 },
        33 => PlayerCommand::Draw {
            kind: BuildingKind::Palisade,
            corners: vec![Tile::new(12, 12), Tile::new(20, 14 + (t % 9) as i32)],
            thick: 1,
            towers: false,
            level: 1,
        },
        44 => PlayerCommand::Merge { into: first, from: ids },
        _ => return None,
    })
}

#[test]
fn peers_with_different_delays_agree_on_every_tick() {
    let map = ground();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1, 0), seat(2, 1), seat(3, 1)] };
    let relay = local_relay(&[1, 2, 3], Some(PlayerCommand::Begin(setup)));
    let mut peers: Vec<_> = [(1, 1), (2, 5), (3, 40)]
        .into_iter()
        .map(|(p, delay)| {
            let mut a = app();
            a.insert_resource(Map(map.clone()));
            (a, LockstepDriver::new(p, delay), MemTransport::new(relay.clone(), p), Vec::new())
        })
        .collect();
    let mut most = 0;
    for round in 0..1600u64 {
        for (i, (app, driver, transport, hashes)) in peers.iter_mut().enumerate() {
            // One is called half as often, another stops for a while.
            if (i == 1 && round % 2 == 1) || (i == 2 && (300..320).contains(&round)) {
                continue;
            }
            let t = driver.tick;
            if let Some(c) = whim(app, driver.local_player, t) {
                driver.push(c);
            }
            if driver.advance(app.world_mut(), transport) {
                hashes.push(hash(app));
                most = most.max(companies(app, 1).len());
            }
            assert_eq!(driver.failure(), None);
        }
    }
    let least = peers.iter().map(|p| p.3.len()).min().unwrap();
    assert!(least > 600, "the slowest peer played {least} ticks");
    for p in &peers[1..] {
        assert_eq!(p.3[..least], peers[0].3[..least]);
    }
    assert!(peers[0].3.windows(2).filter(|w| w[0] != w[1]).count() > 500);
    assert!(most > 1, "no order to split was ever carried out");
}

#[test]
fn one_wrong_bit_stops_the_match_for_everyone() {
    let map = ground();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1, 0), seat(2, 1)] };
    let relay = local_relay(&[1, 2], Some(PlayerCommand::Begin(setup)));
    let mut peers: Vec<_> = (1..=2)
        .map(|p| {
            let mut a = app();
            a.insert_resource(Map(map.clone()));
            (a, LockstepDriver::new(p, 2), MemTransport::new(relay.clone(), p))
        })
        .collect();
    for round in 0..200 {
        if round == 30 {
            get_mut::<Treasury>(peers[1].0.world_mut(), 1).unwrap().0.add(Good::Wood, 1);
        }
        for (app, driver, transport) in &mut peers {
            driver.advance(app.world_mut(), transport);
        }
    }
    for (_, driver, _) in &peers {
        let Some(NetFailure::Sync(SyncFailure::Mismatch { completed_tick, .. })) = driver.failure() else {
            panic!("nobody noticed: {:?}", driver.failure());
        };
        assert_eq!(*completed_tick, 2 * HASH_INTERVAL);
        assert!(driver.tick < 60);
    }
}

#[test]
fn the_delay_follows_the_connection_and_no_order_is_lost_or_doubled() {
    let map = ground();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1, 0), seat(2, 1)] };
    let relay = local_relay(&[1, 2], Some(PlayerCommand::Begin(setup)));
    let mut a = app();
    a.insert_resource(Map(map.clone()));
    let (mut driver, mut transport) = (LockstepDriver::new(1, 2), MemTransport::new(relay.clone(), 1));
    driver.adaptive = true;
    let mut other = MemTransport::new(relay, 2);
    let mut sent = 0;
    let (mut longest, mut at) = (0, 0);
    for round in 0..4000u64 {
        // The other peer's input arrives in clumps at first, and well ahead later.
        let ahead = if round < 600 { if round % 5 == 0 { round + 2 } else { 0 } } else { round + 30 };
        while at <= ahead.min(driver.tick + 30) && ahead > 0 {
            other.submit(at, 2, vec![]);
            at += 1;
        }
        if round % 10 == 0 && sent < 300 {
            driver.push(PlayerCommand::Tribute { to: 2, good: Good::Wood, amount: 1 });
            sent += 1;
        }
        driver.advance(a.world_mut(), &mut transport);
        while transport.batch(driver.tick + 1000).is_some() {}
        longest = longest.max(driver.delay());
        if driver.tick % 20 == 0 && driver.tick > 0 {
            other.report_state(driver.tick, hash(&a));
        }
    }
    assert!(longest > 2, "stalls never lengthened the delay");
    assert_eq!(driver.delay(), saladin_protocol::net::DELAY_MIN, "a calm line never shortened it");
    let given = driver_orders(&mut transport, driver.tick);
    assert_eq!(given, sent, "orders were lost or doubled");
}

fn driver_orders(t: &mut MemTransport, ticks: u64) -> usize {
    let mut fresh = t.again();
    (0..ticks).filter_map(|i| fresh.batch(i)).flatten().filter(|(p, _)| *p == 1).map(|(_, c)| c.len()).sum()
}

struct Client {
    app: bevy_app::App,
    driver: Option<LockstepDriver>,
    net: TcpTransport,
    hashes: Vec<u64>,
    /// The tick his own part of the match begins with.
    first: u64,
    map: Arc<GameMap>,
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = ready() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Client {
    fn connect(addr: &str, intent: JoinIntent, map: &Arc<GameMap>) -> Client {
        let net = TcpTransport::connect(addr, "Salama", intent).unwrap();
        Client { app: app(), driver: None, net, hashes: Vec::new(), first: 0, map: map.clone() }
    }

    fn poll(&mut self) -> bool {
        let lobby = self.net.lobby();
        let Some(setup) = lobby.setup else { return false };
        if self.driver.is_none() {
            // The room thinks in seeds; this ground stands in for theirs.
            assert_eq!(setup.map, self.map.spec());
            let Some((tick, save)) = self.net.opening() else { return false };
            match save {
                Some(save) => {
                    let loaded = saladin_protocol::save::Loaded::read(&save).unwrap();
                    loaded.restore(self.app.world_mut(), self.map.clone()).unwrap();
                }
                None => {
                    self.app.insert_resource(Map(self.map.clone()));
                }
            }
            self.first = tick;
            self.net.tell(&Msg::MapReady { digest: self.map.digest() });
            self.driver = Some(LockstepDriver::from(lobby.you, 3, tick));
        }
        let driver = self.driver.as_mut().unwrap();
        let played = driver.advance(self.app.world_mut(), &mut self.net);
        if played {
            self.hashes.push(hash(&self.app));
        }
        played
    }

    fn tick(&self) -> u64 {
        self.driver.as_ref().map_or(0, |d| d.tick)
    }
}

fn play_until(clients: &mut [&mut Client], tick: u64) {
    let start = Instant::now();
    while clients.iter().any(|c| c.tick() < tick) {
        let mut any = false;
        for c in clients.iter_mut() {
            if c.tick() < tick {
                any |= c.poll();
            }
            let failure = c.driver.as_ref().and_then(|d| d.failure().cloned());
            assert_eq!(failure, None);
        }
        if !any {
            std::thread::sleep(Duration::from_micros(200));
        }
        assert!(start.elapsed() < Duration::from_secs(120), "stuck at {:?}", clients.iter().map(|c| c.tick()).collect::<Vec<_>>());
    }
}

#[test]
fn a_dropped_player_is_minded_comes_back_and_agrees_again() {
    let spec = MapSpec { seed: 5, theatre: Theatre::Outremer, players: 2 };
    let map = Arc::new(GameMap::generate(spec));
    let addr = spawn_host_relay("127.0.0.1:0").unwrap().to_string();
    let mut a = Client::connect(&addr, JoinIntent::CreateRoom, &map);
    let code = wait("a room", || a.net.lobby().room_code);
    let mut b = Client::connect(&addr, JoinIntent::JoinRoom { code: code.clone() }, &map);
    let token = wait("a seat", || Some(b.net.lobby().token).filter(|t| *t != 0));
    a.net.tell(&Msg::SetMap { seed: spec.seed, theatre: spec.theatre, rules: Rules::ALL });
    wait("the map", || a.net.lobby().lobby.filter(|l| l.seed == 5 && l.seats.len() == 2));
    a.net.tell(&Msg::SetReady { ready: true });
    b.net.tell(&Msg::SetReady { ready: true });
    wait("both ready", || a.net.lobby().lobby.filter(|l| l.may_start()));
    a.net.tell(&Msg::Start);
    play_until(&mut [&mut a, &mut b], 60);
    let ids = companies(&mut b.app, 2);
    b.driver.as_mut().unwrap().push(march(ids, 100, 100));
    play_until(&mut [&mut a, &mut b], 100);
    assert_eq!(a.hashes, b.hashes);

    drop(b);
    play_until(&mut [&mut a], 1400);
    assert!(get::<Realm>(a.app.world(), 2).unwrap().stewarded, "nobody minds the absent player's realm");
    assert!(get::<Mind>(a.app.world(), 2).is_some());

    let wrong = Client::connect(&addr, JoinIntent::Rejoin { code: code.clone(), token: token ^ 1 }, &map);
    wait("a refusal", || wrong.net.lobby().error);
    let mut b = Client::connect(&addr, JoinIntent::Rejoin { code: code.clone(), token }, &map);
    let mut w = Client::connect(&addr, JoinIntent::Spectate { code }, &map);
    let start = Instant::now();
    while b.driver.is_none() || w.driver.is_none() {
        for c in [&mut a, &mut b, &mut w] {
            c.poll();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "the match so far never came");
    }
    assert!(b.first >= 1390 && w.first >= 1390, "played {} ticks again rather than taking a snapshot", b.first);
    play_until(&mut [&mut a, &mut b, &mut w], 1700);
    wait("his seat back", || {
        b.poll();
        b.net.active_from()
    });
    play_until(&mut [&mut a, &mut b, &mut w], 1760);
    assert!(!get::<Realm>(b.app.world(), 2).unwrap().stewarded, "his realm was not given back");
    let ids = companies(&mut b.app, 2);
    b.driver.as_mut().unwrap().push(PlayerCommand::Split { company: ids[0], men: 4 });
    play_until(&mut [&mut a, &mut b, &mut w], 1800);
    let end = a.tick().min(b.tick()).min(w.tick()) as usize;
    for late in [&b, &w] {
        let first = late.first as usize;
        assert_eq!(a.hashes[first..end], late.hashes[..end - first]);
    }
    assert_eq!(companies(&mut a.app, 2).len(), ids.len() + 1, "his orders no longer count");
}

#[test]
fn a_guest_whose_match_differs_stops_and_leaves_the_others_playing() {
    let spec = MapSpec { seed: 5, theatre: Theatre::Outremer, players: 2 };
    let map = Arc::new(GameMap::generate(spec));
    let addr = spawn_host_relay("127.0.0.1:0").unwrap().to_string();
    let mut a = Client::connect(&addr, JoinIntent::CreateRoom, &map);
    let code = wait("a room", || a.net.lobby().room_code);
    a.net.tell(&Msg::SetMap { seed: spec.seed, theatre: spec.theatre, rules: Rules::ALL });
    let bot = Msg::AddBot { difficulty: Difficulty::Normal, persona: Persona::Raider, faction: Faction::Crusader, team: 1 };
    a.net.tell(&bot);
    a.net.tell(&Msg::SetReady { ready: true });
    wait("ready", || a.net.lobby().lobby.filter(|l| l.may_start()));
    a.net.tell(&Msg::Start);
    play_until(&mut [&mut a], 620);
    let mut w = Client::connect(&addr, JoinIntent::Spectate { code }, &map);
    while w.driver.is_none() {
        a.poll();
        w.poll();
    }
    get_mut::<Treasury>(w.app.world_mut(), 1).unwrap().0.add(Good::Wood, 1);
    let start = Instant::now();
    while w.driver.as_ref().unwrap().failure().is_none() {
        a.poll();
        w.poll();
        assert!(start.elapsed() < Duration::from_secs(20), "a watcher drifted and nobody noticed");
    }
    let from = a.tick();
    play_until(&mut [&mut a], from + 100);
}

#[test]
fn a_client_of_another_version_is_told_so() {
    let addr = spawn_host_relay("127.0.0.1:0").unwrap();
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.write_all(&[4, 0, 0, 0, 1, 0, 9, 9]).unwrap();
    let mut len = [0; 4];
    std::io::Read::read_exact(&mut s, &mut len).unwrap();
    let mut frame = vec![0; u32::from_le_bytes(len) as usize];
    std::io::Read::read_exact(&mut s, &mut frame).unwrap();
    assert!(matches!(saladin_protocol::net_msg::decode(&frame), Ok(Msg::Reject { .. })));
    assert_eq!(u16::from_le_bytes([frame[0], frame[1]]), PROTOCOL_VERSION);
}

#[test]
fn a_peer_driven_through_devctl_stays_identical_to_a_plain_one() {
    let map = ground();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1, 0), seat(2, 1)] };
    let relay = local_relay(&[1, 2], Some(PlayerCommand::Begin(setup)));
    let mut plain = app();
    let mut driven = app();
    let port = devctl::attach(&mut driven, 0).unwrap();
    for a in [&mut plain, &mut driven] {
        a.insert_resource(Map(map.clone()));
    }
    let (mut d1, mut d2) = (LockstepDriver::new(1, 2), LockstepDriver::new(2, 2));
    let (mut t1, mut t2) = (MemTransport::new(relay.clone(), 1), MemTransport::new(relay, 2));
    let (mut h1, mut h2) = (Vec::new(), Vec::new());
    let socket = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut read = BufReader::new(socket.try_clone().unwrap());
    let mut write = socket;
    let asks = [
        r#"{"query":"state","player":2,"types":["Company","Body","Tick"]}"#.to_string(),
        r#"{"cmd":{"Order":{"companies":[COMPANY],"intent":{"task":"March","at":{"x":20.5,"y":18}}}}}"#.into(),
        r#"{"query":"probe","player":2,"kind":"House","at":{"tx":30,"ty":30}}"#.into(),
        r#"{"query":"path","player":2,"from":[30,30],"to":[10.5,30]}"#.into(),
        r#"{"cmd":{"Build":{"kind":"House","at":{"tx":44,"ty":30},"facing":0}}}"#.into(),
        r#"{"cmd":{"Build":{"kind":"Mill","at":{"tx":44,"ty":30},"facing":0}}}"#.into(),
        r#"{"query":"invariants"}"#.into(),
        r#"{"query":"feedback"}"#.into(),
        r#"{"query":"hashes"}"#.into(),
        r#"{"query":"terrain","at":{"tx":8,"ty":8},"radius":3}"#.into(),
    ];
    let mut answers = Vec::new();
    for round in 0..600 {
        if d1.advance(plain.world_mut(), &mut t1) {
            h1.push(hash(&plain));
        }
        if d2.advance(driven.world_mut(), &mut t2) {
            devctl::capture_feedback(driven.world_mut());
            h2.push(hash(&driven));
        }
        if round >= 40 && round % 40 == 0
            && let Some(ask) = asks.get(round / 40 - 1)
        {
            let company = companies(&mut driven, 2)[0];
            writeln!(write, "{}", ask.replace("COMPANY", &company.to_string())).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let mut line = String::new();
            std::thread::scope(|s| {
                s.spawn(|| {
                    read.read_line(&mut line).unwrap();
                    tx.send(()).unwrap();
                });
                while rx.try_recv().is_err() {
                    driven.update();
                }
            });
            answers.push(serde_json::from_str::<serde_json::Value>(&line).unwrap());
            devctl::take_outbox(driven.world_mut()).into_iter().for_each(|c| d2.push(c));
        }
    }
    let n = h1.len().min(h2.len());
    assert!(n > 500);
    assert_eq!(h1[..n], h2[..n]);
    assert_eq!(answers.len(), asks.len());
    assert!(answers.iter().all(|a| a["ok"] == true), "{answers:#?}");
    assert!(answers[0]["Body"].as_object().unwrap().values().all(|b| b["pos"]["x"].is_f64()));
    assert_eq!(answers[2]["fits"], true);
    assert_eq!(answers[3]["reaches"], true);
    assert_eq!(answers[6]["broken"], serde_json::json!([]));
    assert_eq!(answers[7]["feedback"][0]["text"], "Requires a Farm");
    let company = companies(&mut plain, 2)[0];
    assert!(dist(get::<Route>(plain.world(), company).unwrap().anchor, Tile::new(20, 18).centre()) < fx!("1"));
}
