//! What a team knows, and above all what it does not.

use bevy_app::App;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece};
use saladin_protocol::systems::{Known, known};
use saladin_protocol::*;
use saladin_sim::sight::Memory;
use saladin_sim::*;
use std::collections::BTreeMap;
use std::sync::Arc;

fn t(x: i32, y: i32) -> Tile {
    Tile::new(x, y)
}

/// Open ground, three seats, and a wood across the middle.
fn field(rules: Rules, teams: [u8; 3]) -> App {
    let mut rows = vec![vec!['.'; 96]; 96];
    (rows[8][8], rows[87][87], rows[8][87]) = ('1', '2', '3');
    for row in &mut rows[40..56] {
        row[40..56].fill('f');
    }
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let map = GameMap::from_ascii(&art.join("\n"));
    let seats = (1..=3)
        .map(|player| SeatSetup {
            player,
            name: format!("Salama {player}"),
            faction: if player == 1 { Faction::Crusader } else { Faction::Ayyubid },
            team: teams[player as usize - 1],
            control: Control::Human,
        })
        .collect();
    let setup = MatchSetup { map: map.spec(), rules, seats };
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    give(&mut app, 0, C::Begin(setup));
    run(&mut app, 1);
    app
}

fn give(app: &mut App, player: u64, c: C) {
    app.world_mut().resource_mut::<CommandQueue>().0.push((player, c));
}

fn run(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        step(app.world_mut());
    }
}

fn company(app: &mut App, player: u64, kind: CompanyKind, at: Tile) -> u64 {
    raise_company(app.world_mut(), player, kind, usize::from(company_def(kind).men), at.centre(), 0)
}

fn march(app: &mut App, player: u64, id: u64, to: Tile) {
    let intent = Intent::to(Task::March, to.centre());
    give(app, player, C::Order { companies: vec![id], intent, queued: false });
}

fn spots(app: &App, team: u8, id: u64) -> bool {
    known(app.world(), team).companies.iter().any(|b| b.id == id)
}

/// The truth about every building, as a memory would hold it.
fn truth(app: &mut App) -> BTreeMap<u64, Memory> {
    let w = app.world_mut();
    let mut q = w.query::<(&GameId, &Owner, &Building, &Health, Option<&Gate>)>();
    q.iter(w)
        .map(|(id, o, b, h, g)| {
            let open = g.is_some_and(|g| g.open);
            let Building { kind, at, facing, level, state } = *b;
            (id.0, Memory { id: id.0, owner: o.0, kind, at, facing, level, state, hp: h.hp, open })
        })
        .collect()
}

fn shows(app: &App, team: u8, m: &Memory) -> bool {
    placement::covered(m.kind, m.at, m.facing)
        .any(|p| app.world().resource::<Vision>().sees(team, p.centre()))
}

#[test]
fn nothing_is_told_that_was_not_seen() {
    let mut app = field(Rules::ALL, [0, 1, 2]);
    let kinds = [CompanyKind::Knights, CompanyKind::Turkmens, CompanyKind::Archers];
    let mut own = Vec::new();
    for n in 0..9u64 {
        let player = n % 3 + 1;
        let at = [t(20, 20), t(76, 76), t(76, 20)][n as usize % 3].step(n as i32 * 2 - 8, 6);
        own.push((player, company(&mut app, player, kinds[n as usize % 3], at)));
        let wall = [t(22, 30), t(70, 64), t(66, 26)][n as usize % 3].step(n as i32, 0);
        raise_piece(app.world_mut(), player, BuildingKind::Wall, wall, 0, 1);
    }
    let gate = raise_piece(app.world_mut(), 1, BuildingKind::Gatehouse, t(34, 34), 0, 1);
    let mut rng = Rng::new(7);
    // What each building was when each team last had it in view.
    let mut last: [BTreeMap<u64, Memory>; 3] = Default::default();
    let (mut met, mut remembered) = (0, 0);
    for n in 0..3000u64 {
        if n % 60 == 0 {
            let (player, id) = own[(n / 60) as usize % own.len()];
            march(&mut app, player, id, t(rng.range_i32(14, 82), rng.range_i32(14, 82)));
        }
        if n == 1500 {
            get_mut::<Health>(app.world_mut(), gate).unwrap().hp -= 300;
        }
        let looked = app.world().resource::<Tick>().0.is_multiple_of(10);
        run(&mut app, 1);
        let now = truth(&mut app);
        for team in 0..3u8 {
            let Known { companies, people, buildings } = known(app.world(), team);
            let vision = app.world().resource::<Vision>();
            for b in &companies {
                assert_ne!(b.owner, u64::from(team) + 1, "told of its own");
                let men: Vec<V2> = commands::men_of(app.world(), b.id)
                    .iter()
                    .map(|m| app.world().get::<Body>(m.1).unwrap().pos)
                    .filter(|&p| vision.sees(team, p))
                    .collect();
                assert_eq!(men.len(), usize::from(b.men), "counted men out of sight");
                met += 1;
            }
            assert!(people.iter().all(|p| vision.sees(team, p.2)), "a settler in the dark");
            let seen = &mut last[usize::from(team)];
            if looked {
                for m in now.values().filter(|m| m.owner != u64::from(team) + 1 && shows(&app, team, m)) {
                    // The look comes before the tick's work, so a gate may have swung since.
                    let told = buildings.iter().find(|b| b.id == m.id).expect("in plain view and unknown");
                    assert_eq!((told.at, told.kind, told.owner), (m.at, m.kind, m.owner));
                    seen.insert(m.id, *told);
                }
            }
            assert_eq!(buildings, seen.values().copied().collect::<Vec<_>>(), "team {team} at {n}");
            remembered += buildings.iter().filter(|m| !shows(&app, team, m)).count();
        }
    }
    assert!(met > 200 && remembered > 1000, "too little happened: {met}, {remembered}");
}

#[test]
fn a_company_lies_in_wait_in_a_wood_until_somebody_is_on_top_of_it() {
    let mut app = field(Rules::ALL, [0, 1, 2]);
    let waiting = company(&mut app, 2, CompanyKind::SpearGuard, t(47, 47));
    let scout = company(&mut app, 1, CompanyKind::Knights, t(36, 47));
    run(&mut app, 20);
    let v = app.world().resource::<Vision>();
    assert!(v.sees(0, t(47, 47).centre()), "the wood itself is in view");
    assert!(!spots(&app, 0, waiting) && spots(&app, 1, scout), "the ambush is for one side only");
    // Moving gives it away, standing still again hides it.
    march(&mut app, 2, waiting, t(49, 50));
    run(&mut app, 20);
    assert!(spots(&app, 0, waiting), "men on the move went unseen");
    run(&mut app, 200);
    assert!(!spots(&app, 0, waiting));
    // Having just struck gives it away as well.
    let now = app.world().resource::<Tick>().0;
    get_mut::<Nerve>(app.world_mut(), waiting).unwrap().last_blow = now;
    run(&mut app, 20);
    assert!(spots(&app, 0, waiting));
    run(&mut app, 120);
    assert!(!spots(&app, 0, waiting));
    march(&mut app, 1, scout, t(45, 50));
    run(&mut app, 200);
    assert!(spots(&app, 0, waiting), "they walked past each other");
}

#[test]
fn what_fell_out_of_sight_still_stands_in_memory() {
    let mut app = field(Rules::ALL, [0, 1, 2]);
    let house = raise_piece(app.world_mut(), 2, BuildingKind::House, t(30, 70), 0, 1);
    let recalls = |app: &App| app.world().resource::<Vision>().0[0].recall(house).copied();
    run(&mut app, 20);
    assert_eq!(recalls(&app), None, "known before anybody went there");
    let scout = company(&mut app, 1, CompanyKind::Turcopoles, t(30, 60));
    run(&mut app, 20);
    let as_seen = recalls(&app).expect("in plain view");
    march(&mut app, 1, scout, t(30, 20));
    run(&mut app, 400);
    despawn(app.world_mut(), house);
    run(&mut app, 20);
    assert_eq!(recalls(&app), Some(as_seen), "word of it came from nowhere");
    assert_eq!(known(app.world(), 0).buildings.len(), 1);
    march(&mut app, 1, scout, t(30, 60));
    run(&mut app, 400);
    assert_eq!(recalls(&app), None, "they looked at bare ground and saw a house");
}

#[test]
fn drawings_and_traps_are_not_seen_across_a_field() {
    let mut app = field(Rules::ALL, [0, 1, 2]);
    let trench = raise_piece(app.world_mut(), 1, BuildingKind::PitchTrench, t(24, 24), 0, 1);
    let stakes = raise_piece(app.world_mut(), 1, BuildingKind::Stakes, t(20, 24), 0, 1);
    let planned = (18, 12);
    give(&mut app, 1, C::Build { kind: BuildingKind::House, at: t(planned.0, planned.1), facing: 0 });
    let spy = company(&mut app, 2, CompanyKind::Turkmens, t(24, 32));
    run(&mut app, 20);
    let knows = |app: &App, id| app.world().resource::<Vision>().0[1].recall(id).is_some();
    assert!(knows(&app, stakes) && !knows(&app, trench), "pitch gave itself away, or stakes on grass hid");
    assert!(known(app.world(), 1).buildings.iter().all(|b| b.state != BuildState::Blueprint));
    assert!(app.world().resource::<Vision>().sees(1, t(planned.0, planned.1).centre()));
    march(&mut app, 2, spy, t(24, 27));
    run(&mut app, 100);
    assert!(knows(&app, trench), "a scout standing on it saw nothing");
}

#[test]
fn allies_share_their_eyes_and_the_rule_can_be_switched_off() {
    let mut app = field(Rules::ALL, [0, 1, 0]);
    let far = company(&mut app, 2, CompanyKind::SpearGuard, t(80, 16));
    run(&mut app, 20);
    assert!(spots(&app, 0, far), "player 3 sees it and his ally does not");
    assert!(known(app.world(), 0).companies.iter().all(|b| b.owner == 2));

    let mut app = field(Rules::ALL.without(Rules::FOG), [0, 1, 2]);
    let hidden = company(&mut app, 2, CompanyKind::SpearGuard, t(47, 47));
    run(&mut app, 20);
    assert!((0..3).filter(|&t| t != 1).all(|t| spots(&app, t, hidden)));
}

#[test]
fn a_garrison_is_not_counted_from_outside() {
    let mut app = field(Rules::ALL, [0, 1, 2]);
    let tower = raise_piece(app.world_mut(), 1, BuildingKind::Tower, t(30, 30), 0, 1);
    let inside = company(&mut app, 1, CompanyKind::Crossbows, t(28, 30));
    company(&mut app, 2, CompanyKind::Turkmens, t(38, 30));
    run(&mut app, 20);
    assert!(spots(&app, 1, inside));
    let intent = Intent { subject: tower, ..Intent::to(Task::Occupy, t(30, 30).centre()) };
    give(&mut app, 1, C::Order { companies: vec![inside], intent, queued: false });
    run(&mut app, 400);
    assert!(commands::men_of(app.world(), inside).iter().all(|m| app.world().get::<Housed>(m.1).is_some()));
    assert!(!spots(&app, 1, inside), "the enemy knows who is in the tower");
}

#[test]
fn two_machines_see_the_same() {
    let begin = || {
        let mut app = field(Rules::ALL, [0, 1, 1]);
        for n in 0..8 {
            let player = n % 3 + 1;
            let id = company(
                &mut app,
                player,
                CompanyKind::ALL[n as usize + 1],
                t(20 + n as i32 * 7, 20 + (n % 3) as i32 * 26),
            );
            raise_piece(app.world_mut(), player, BuildingKind::Tower, t(20 + n as i32 * 7, 34), 0, 1);
            march(&mut app, player, id, t(76 - n as i32 * 7, 72 - (n % 3) as i32 * 26));
        }
        app
    };
    let (mut a, mut b) = (begin(), begin());
    let mut views = std::collections::BTreeSet::new();
    for n in 0..1200 {
        run(&mut a, 1);
        run(&mut b, 1);
        let hash = |app: &App| app.world().resource::<StateHash>().0;
        assert_eq!(hash(&a), hash(&b), "parted at tick {n}");
        views.insert(a.world().resource::<Vision>().0[0].spotted.clone());
    }
    assert!(views.len() > 2, "nobody came in or out of view");
}
