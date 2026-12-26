//! Castles as a player meets them: who gets in, how, and what it costs.

use bevy_app::App;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece};
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

fn t(x: i32, y: i32) -> Tile {
    Tile::new(x, y)
}

/// Open grass with two seats in opposite corners, and a pond in a third.
fn field() -> App {
    let mut rows = vec![vec!['.'; 64]; 64];
    rows[6][6] = '1';
    rows[57][57] = '2';
    for row in rows.iter_mut().take(12) {
        row[56..].fill('=');
    }
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let map = GameMap::from_ascii(&art.join("\n"));
    let seat = |player, faction, team| SeatSetup {
        player,
        name: format!("Salama {player}"),
        faction,
        team,
        control: Control::Human,
    };
    let seats = vec![seat(1, Faction::Crusader, 0), seat(2, Faction::Ayyubid, 1)];
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    ask(&mut app, 0, C::Begin(setup)).unwrap();
    app
}

fn ask(app: &mut App, player: u64, c: C) -> Result<(), Why> {
    app.world_mut().resource_mut::<CommandQueue>().0.push((player, c));
    run(app, 1);
    app.world().resource::<Refusals>().0.first().map_or(Ok(()), |r| Err(r.why))
}

fn run(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        step(app.world_mut());
        let broken = invariants::check(app.world());
        assert!(broken.is_empty(), "tick {}: {broken:?}", app.world().resource::<Tick>().0);
    }
}

fn piece(app: &mut App, player: u64, kind: BuildingKind, at: Tile, facing: u8, level: u8) -> u64 {
    raise_piece(app.world_mut(), player, kind, at, facing, level)
}

/// A standing piece whose middle is on a tile.
fn over(app: &mut App, player: u64, kind: BuildingKind, on: Tile, facing: u8, level: u8) -> u64 {
    piece(app, player, kind, placement::astride(kind, on, facing), facing, level)
}

fn wide(kind: BuildingKind) -> i32 {
    structure_def(kind).size.0
}

fn company(app: &mut App, player: u64, kind: CompanyKind, at: Tile) -> u64 {
    raise_company(app.world_mut(), player, kind, usize::from(company_def(kind).men), at.centre(), 0)
}

fn order(app: &mut App, player: u64, id: u64, task: Task, subject: u64, at: Tile) {
    let intent = Intent { subject, ..Intent::to(task, at.centre()) };
    ask(app, player, C::Order { companies: vec![id], intent, queued: false }).unwrap();
}

fn state(app: &App, id: u64) -> Option<BuildState> {
    get::<Building>(app.world(), id).map(|b| b.state)
}

fn hp(app: &App, id: u64) -> i32 {
    get::<Health>(app.world(), id).unwrap().hp
}

fn bodies(app: &App, id: u64) -> Vec<Body> {
    let mut men = commands::men_of(app.world(), id);
    men.sort_unstable();
    men.iter().map(|m| *app.world().get::<Body>(m.1).unwrap()).collect()
}

fn aloft(app: &App, id: u64) -> usize {
    bodies(app, id).iter().filter(|b| b.layer == Layer::Walkway).count()
}

/// Ticks until `done`, or a failure after `limit`.
fn until(app: &mut App, limit: u64, what: &str, done: impl Fn(&App) -> bool) -> u64 {
    for n in 0..limit {
        if done(app) {
            return n;
        }
        run(app, 1);
    }
    panic!("{what} did not happen within {limit} ticks");
}

/// A closed ring of wall round the middle of the map, a stair inside it at
/// (28, 33) with its foot to the east.
fn ring(app: &mut App, level: u8) -> Vec<u64> {
    let mut out = Vec::new();
    for n in 26..=38 {
        for at in [t(n, 26), t(n, 38), t(26, n), t(38, n)] {
            if app.world().resource::<Works>().cell(at).is_none() {
                out.push(piece(app, 1, BuildingKind::Wall, at, 0, level));
            }
        }
    }
    piece(app, 1, BuildingKind::Stair, t(27, 33), 1, 1);
    run(app, 1);
    out
}

/// The places a way leads through, tile by tile where it climbs.
fn way(app: &App, team: u8, from: (Tile, Layer), to: (Tile, Layer)) -> Vec<(Tile, Layer)> {
    let spot = |(t, layer): (Tile, Layer)| Spot { at: t.centre(), layer };
    let mut astar = AStar::new();
    systems::path_between(app.world(), &mut astar, team, CompanyKind::Sergeants, spot(from), spot(to))
        .into_iter()
        .map(|p| (Tile::under(p.at), p.layer))
        .collect()
}

const G: Layer = Layer::Ground;
const W: Layer = Layer::Walkway;

#[test]
fn a_man_on_the_wall_and_one_at_its_foot_are_not_neighbours() {
    let mut app = field();
    ring(&mut app, 2);
    let works = app.world().resource::<Works>();
    assert!(!works.in_touch((t(25, 30), G), (t(26, 30), W)), "they strike each other through the wall");
    assert!(!works.may_step(0, (t(25, 30), G), (t(26, 30), W), false));
    assert!(!works.may_step(0, (t(26, 30), W), (t(27, 30), G), false), "off the top");
    assert!(works.in_touch((t(28, 33), G), (t(27, 33), W)), "nobody can fight for the stair");
    // The way up is the stair, for whoever stands at its foot, and only there.
    let up = way(&app, 0, (t(32, 32), G), (t(26, 30), W));
    assert!(up.contains(&(t(28, 33), G)) && up.contains(&(t(27, 33), W)), "{up:?}");
    assert!(!way(&app, 1, (t(32, 32), G), (t(26, 30), W)).is_empty(), "a taken stair is a way up");
    assert!(way(&app, 0, (t(20, 30), G), (t(26, 30), W)).is_empty(), "straight up the outer face");
    assert!(way(&app, 0, (t(20, 30), G), (t(32, 32), G)).is_empty(), "through a closed ring");
}

#[test]
fn a_tower_door_is_barred_to_the_enemy_but_not_its_stairs_down() {
    let mut app = field();
    ring(&mut app, 1);
    let tower = t(26 - wide(BuildingKind::Tower), 24);
    piece(&mut app, 1, BuildingKind::Tower, tower, 0, 1);
    run(&mut app, 1);
    let works = app.world().resource::<Works>();
    let (out, up) = ((tower.step(-1, 0), G), (tower, W));
    assert!(works.may_step(0, out, up, false) && !works.may_step(1, out, up, false));
    assert!(works.may_step(1, up, out, false));
    piece(&mut app, 1, BuildingKind::Gatehouse, t(44, 30), 1, 1);
    run(&mut app, 1);
    let works = app.world().resource::<Works>();
    let (out, up) = ((t(43, 30), G), (t(44, 30), W));
    assert!(works.may_step(0, out, up, false) && !works.may_step(1, out, up, false));
}

#[test]
fn fallen_stones_are_a_ramp_up_a_low_wall_but_not_up_a_high_one() {
    let climbed = |level: u8| {
        let mut app = field();
        for x in [30, 31] {
            piece(&mut app, 1, BuildingKind::Wall, t(x, 30), 0, level);
        }
        run(&mut app, 1);
        let outer = app.world().resource::<Works>().cell(t(30, 30)).unwrap().id;
        get_mut::<Health>(app.world_mut(), outer).unwrap().hp = 1;
        let ram = company(&mut app, 2, CompanyKind::Ram, t(27, 30));
        order(&mut app, 2, ram, Task::Attack, outer, t(30, 30));
        until(&mut app, 600, "the breach", |a| state(a, outer) == Some(BuildState::Rubble));
        app.world().resource::<Works>().may_step(1, (t(30, 30), G), (t(31, 30), W), false)
    };
    assert!(climbed(1) && !climbed(2));
}

#[test]
fn men_with_buckets_save_a_burning_gate() {
    let left = |guard: bool| {
        let mut app = field();
        let gate = piece(&mut app, 1, BuildingKind::Gatehouse, t(30, 30), 1, 1);
        let fire = company(&mut app, 2, CompanyKind::Naffatun, t(37, 30));
        order(&mut app, 2, fire, Task::Attack, gate, t(30, 30));
        until(&mut app, 600, "the fire", |a| get::<Burning>(a.world(), gate).is_some());
        for (man, _) in commands::men_of(app.world(), fire) {
            despawn(app.world_mut(), man);
        }
        despawn(app.world_mut(), fire);
        if guard {
            company(&mut app, 1, CompanyKind::Sergeants, t(29, 30));
        }
        until(&mut app, 4000, "the end of the fire", |a| get::<Burning>(a.world(), gate).is_none());
        hp(&app, gate)
    };
    let (alone, tended) = (left(false), left(true));
    assert!(tended > alone, "{tended} left with buckets and {alone} without");
}

#[test]
fn men_walk_the_wall_by_its_stair_and_come_down_again() {
    let mut app = field();
    let wall = ring(&mut app, 2);
    let id = company(&mut app, 1, CompanyKind::Crossbows, t(32, 32));
    order(&mut app, 1, id, Task::Occupy, wall[8], t(32, 32));
    let mut last = bodies(&app, id);
    for _ in 0..900 {
        run(&mut app, 1);
        let now = bodies(&app, id);
        let works = app.world().resource::<Works>();
        for (a, b) in last.iter().zip(&now).filter(|(a, b)| a.layer != b.layer) {
            let (from, to) = ((Tile::under(a.pos), a.layer), (Tile::under(b.pos), b.layer));
            assert!(works.may_step(0, from, to, false), "climbed from {from:?} to {to:?}");
        }
        last = now;
    }
    assert_eq!(aloft(&app, id), 12, "the wall was not manned");
    order(&mut app, 1, id, Task::March, 0, t(33, 33));
    run(&mut app, 900);
    assert_eq!(aloft(&app, id), 0);
}

#[test]
fn one_order_raises_the_curtain_from_tower_to_tower() {
    let mut app = field();
    for x in 30..50 {
        piece(&mut app, 1, BuildingKind::Wall, t(x, 30), 0, 1);
    }
    piece(&mut app, 1, BuildingKind::Tower, t(50, 30), 0, 1);
    let beyond = piece(&mut app, 1, BuildingKind::Wall, t(50 + wide(BuildingKind::Tower), 30), 0, 1);
    run(&mut app, 1);
    let middle = app.world().resource::<Works>().cell(t(40, 30)).unwrap().id;
    ask(&mut app, 1, C::Upgrade { building: middle }).unwrap();
    let mut q = app.world_mut().query::<(&GameId, &Building, &Raising)>();
    let rising: Vec<u64> = q.iter(app.world()).map(|(id, _, r)| { assert_eq!(r.batch, middle); id.0 }).collect();
    assert_eq!(rising.len(), 20);
    assert!(!rising.contains(&beyond), "the tower did not part them");
    ask(&mut app, 1, C::Cancel { building: middle, whole: true }).unwrap();
    let left = app.world_mut().query::<(&Building, &Raising)>().iter(app.world()).count();
    assert_eq!(left, 0, "called off as one");
}

#[test]
fn a_castle_is_drawn_whole_before_a_stone_is_laid() {
    let mut app = field();
    let corners = vec![t(1, 1), t(17, 1), t(17, 17), t(1, 17), t(1, 1)];
    let line = placement::line_tiles(&corners, 1);
    let gap: Vec<Tile> = line.iter().copied().filter(|&at| at != t(9, 1)).collect();
    assert_eq!(commands::ring(app.world(), 1, &[]), None);
    assert_eq!(commands::ring(app.world(), 1, &line), Some(0), "shown before it is drawn");
    assert_eq!(commands::ring(app.world(), 1, &gap), None, "one tile is enough to walk through");
    ask(&mut app, 1, C::SetLabour { shares: [1, 1, 1, 1, 0] }).unwrap();
    ask(&mut app, 1, C::Draw { kind: BuildingKind::Wall, corners, thick: 1, level: 1, towers: true }).unwrap();
    let count = |app: &mut App, kind| app.world_mut().query::<&Building>().iter(app.world()).filter(|b| b.kind == kind).count();
    assert_eq!(count(&mut app, BuildingKind::Tower), 8, "at each bend and halfway between");
    // The gate goes into the wall while that is still a drawing, turned with it.
    let hand = V2::new(Fx::from_num(13), Fx::from_num(18));
    let (at, facing) = commands::fit(app.world(), 1, BuildingKind::Gatehouse, hand, 1).expect("a wall is right there");
    assert_eq!((at.ty, facing), (17, 0));
    let before = count(&mut app, BuildingKind::Wall);
    ask(&mut app, 1, C::Build { kind: BuildingKind::Gatehouse, at, facing }).unwrap();
    assert_eq!(count(&mut app, BuildingKind::Wall), before - wide(BuildingKind::Gatehouse) as usize);
    assert_eq!(commands::ring(app.world(), 1, &[]), Some(1));
}

#[test]
fn a_thick_wall_holds_three_times_as_long_under_one_order() {
    let took = |thick: i32| {
        let mut app = field();
        for y in 20..40 {
            for x in 30..30 + thick {
                piece(&mut app, 1, BuildingKind::Wall, t(x, y), 0, 1);
            }
        }
        let first = app.world().resource::<Works>().cell(t(30, 30)).unwrap().id;
        let last = app.world().resource::<Works>().cell(t(29 + thick, 30)).unwrap().id;
        let ram = company(&mut app, 2, CompanyKind::Ram, t(29, 30));
        order(&mut app, 2, ram, Task::Attack, first, t(30, 30));
        until(&mut app, 12_000, "the breach", |a| state(a, last) == Some(BuildState::Rubble))
    };
    let (thin, thick) = (took(1), took(3));
    assert!(thick * 10 >= thin * 27, "one tile took {thin} ticks and three took {thick}");
}

#[test]
fn a_falling_wall_drops_its_men_and_leaves_a_ramp() {
    let mut app = field();
    ring(&mut app, 1);
    let under = t(26, 30);
    let id = company(&mut app, 1, CompanyKind::Crossbows, t(32, 32));
    let post = app.world().resource::<Works>().cell(under).unwrap().id;
    order(&mut app, 1, id, Task::Occupy, post, under);
    run(&mut app, 900);
    let cell = *app.world().resource::<Works>().cell(under).unwrap();
    get_mut::<Health>(app.world_mut(), cell.id).unwrap().hp = 1;
    let ram = company(&mut app, 2, CompanyKind::Ram, under.step(-1, 0));
    order(&mut app, 2, ram, Task::Attack, cell.id, under);
    until(&mut app, 200, "the fall", |a| state(a, cell.id) == Some(BuildState::Rubble));
    run(&mut app, 2);
    let fallen: Vec<Body> = bodies(&app, id).into_iter().filter(|b| b.layer == G).collect();
    assert!(!fallen.is_empty());
    let whole = company_def(CompanyKind::Crossbows).hp;
    let hurt = commands::men_of(app.world(), id).iter().filter(|m| hp(&app, m.0) == whole - whole / 5).count();
    assert_eq!(hurt, fallen.len(), "each who fell loses a fifth, and nobody else");
    let works = app.world().resource::<Works>();
    assert!(works.may_stand(1, under, G, false), "a breach nobody can enter");
    assert!(works.pace(under, G) < Fx::ONE && works.vantage(under, G).cover > Fx::ZERO);
    let beside = [(0, 1), (0, -1), (1, 0), (-1, 0)]
        .map(|(x, y)| under.step(x, y))
        .into_iter()
        .find(|&s| works.walkway(s))
        .unwrap();
    assert!(works.may_step(1, (under, G), (beside, W), false), "the heap is no way up");
    assert!(!way(&app, 1, (t(20, 30), G), (t(32, 32), G)).is_empty());
}

#[test]
fn a_gate_knows_its_friends_and_can_be_caught_open_or_seized() {
    let mut app = field();
    let gate = over(&mut app, 1, BuildingKind::Gatehouse, t(30, 30), 0, 1);
    let open = |app: &App| get::<Gate>(app.world(), gate).unwrap().open;
    run(&mut app, 8);
    assert!(!open(&app), "open with nobody about");
    let mine = company(&mut app, 1, CompanyKind::Sergeants, t(30, 33));
    run(&mut app, 8);
    assert!(open(&app));
    ask(&mut app, 1, C::SetGate { building: gate, stance: GateStance::Shut }).unwrap();
    run(&mut app, 8);
    assert!(!open(&app), "shut means shut");
    ask(&mut app, 1, C::SetGate { building: gate, stance: GateStance::Auto }).unwrap();
    run(&mut app, 8);
    let foe = company(&mut app, 2, CompanyKind::SpearGuard, t(30, 24));
    run(&mut app, 20);
    assert!(!open(&app), "it stayed open for the enemy");
    // Caught with a man in the passage, it cannot close.
    let put = |app: &mut App, body: Body| {
        for (_, e) in commands::men_of(app.world(), foe).into_iter().take(2) {
            *app.world_mut().get_mut::<Body>(e).unwrap() = body;
        }
    };
    ask(&mut app, 1, C::SetGate { building: gate, stance: GateStance::Open }).unwrap();
    run(&mut app, 4);
    put(&mut app, Body::at(t(30, 30).centre(), 0));
    ask(&mut app, 1, C::SetGate { building: gate, stance: GateStance::Shut }).unwrap();
    for _ in 0..12 {
        put(&mut app, Body::at(t(30, 30).centre(), 0));
        run(&mut app, 1);
        assert!(open(&app), "it closed on a man");
    }
    order(&mut app, 1, mine, Task::March, 0, t(30, 50));
    order(&mut app, 2, foe, Task::March, 0, t(30, 10));
    until(&mut app, 600, "the gate shutting", |a| !open(a));
    let mut seized = false;
    for _ in 0..12 {
        put(&mut app, Body { layer: W, ..Body::at(t(31, 30).centre(), 0) });
        run(&mut app, 1);
        seized |= open(&app);
    }
    assert!(seized, "whoever holds the windlass did not open it");
}

#[test]
fn a_ditch_stops_engines_slows_men_and_floods_from_the_pond() {
    let mut app = field();
    for y in 16..30 {
        piece(&mut app, 1, BuildingKind::Ditch, t(40, y), 0, 1);
    }
    run(&mut app, 1);
    let works = app.world().resource::<Works>();
    assert!(works.may_stand(1, t(40, 20), G, false) && !works.may_stand(1, t(40, 20), G, true));
    assert!(works.pace(t(40, 20), G) == fx!("0.25") && !works.cell(t(40, 20)).unwrap().flooded);
    // Dug on to the pond, the whole length fills.
    for x in 41..56 {
        piece(&mut app, 1, BuildingKind::Ditch, t(x, 16), 0, 1);
    }
    for y in 11..16 {
        piece(&mut app, 1, BuildingKind::Ditch, t(55, y), 0, 1);
    }
    run(&mut app, 1);
    let works = app.world().resource::<Works>();
    assert!(works.cell(t(40, 29)).unwrap().flooded && !works.may_stand(1, t(40, 20), G, false));
    let id = company(&mut app, 2, CompanyKind::SpearGuard, t(44, 22));
    let intent = Intent::to(Task::Fill, t(40, 22).centre());
    ask(&mut app, 2, C::Order { companies: vec![id], intent, queued: false }).unwrap();
    until(&mut app, 1200, "a causeway", |a| a.world().resource::<Works>().cell(t(40, 22)).is_none());
}

#[test]
fn ladders_take_a_low_wall_and_nothing_higher_and_can_be_thrown_down() {
    let raised = |level, defended| {
        let mut app = field();
        let wall = ring(&mut app, level);
        let target = app.world().resource::<Works>().cell(t(26, 31)).unwrap().id;
        if defended {
            let guard = company(&mut app, 1, CompanyKind::Sergeants, t(31, 32));
            order(&mut app, 1, guard, Task::Occupy, target, t(26, 31));
            run(&mut app, 900);
            assert!(aloft(&app, guard) > 8);
        }
        assert!(wall.contains(&target));
        let id = company(&mut app, 2, CompanyKind::SpearGuard, t(23, 31));
        order(&mut app, 2, id, Task::Occupy, target, t(26, 31));
        let mut most = 0;
        for _ in 0..3000 {
            run(&mut app, 1);
            most = most.max(aloft(&app, id));
        }
        most
    };
    assert!(raised(1, false) >= 8, "an empty low wall was not taken");
    assert_eq!(raised(2, false), 0, "a ladder reached a high wall");
    assert!(raised(1, true) <= 3, "ladders went up under a full guard");
}

#[test]
fn a_gallery_brings_a_wall_down_unless_the_garrison_comes_out() {
    // How long the digging takes, or `None` while the wall stands after four minutes.
    let dug = |guard: Option<Tile>| {
        let mut app = field();
        let mine = piece(&mut app, 1, BuildingKind::Wall, t(30, 30), 0, 2);
        for y in (25..30).chain(31..36) {
            piece(&mut app, 1, BuildingKind::Wall, t(30, y), 0, 2);
        }
        let id = company(&mut app, 2, CompanyKind::SpearGuard, t(28, 30));
        order(&mut app, 2, id, Task::Attack, mine, t(30, 30));
        if let Some(at) = guard {
            let guard = company(&mut app, 1, CompanyKind::Sergeants, at);
            if at.tx < 30 {
                order(&mut app, 1, guard, Task::Attack, id, t(28, 30));
            }
        }
        (0..240 * 20).find(|_| {
            run(&mut app, 1);
            state(&app, mine) == Some(BuildState::Rubble)
        })
    };
    let quiet = dug(None).expect("nobody hindered them");
    let countered = dug(Some(t(32, 30))).expect("a gallery met from within is slowed, not stopped");
    assert!(countered * 2 > quiet * 3, "{quiet} ticks alone and {countered} against a countermine");
    assert_eq!(dug(Some(t(28, 34))), None, "they dug on with the garrison among them");
}

#[test]
fn a_lit_trench_burns_its_whole_length_and_waits_to_be_filled_again() {
    let mut app = field();
    let trench: Vec<u64> =
        (28..36).map(|x| piece(&mut app, 1, BuildingKind::PitchTrench, t(x, 30), 0, 1)).collect();
    let foe = company(&mut app, 2, CompanyKind::SpearGuard, t(31, 30));
    let before: i32 = commands::men_of(app.world(), foe).iter().map(|m| hp(&app, m.0)).sum();
    ask(&mut app, 1, C::Ignite { building: trench[0] }).unwrap();
    run(&mut app, 10 * 20);
    assert!(trench.iter().all(|&p| get::<Burning>(app.world(), p).is_some()), "it did not run along");
    let after: i32 = commands::men_of(app.world(), foe).iter().map(|m| hp(&app, m.0)).sum();
    assert!(after < before - 100, "{before} to {after}");
    run(&mut app, 30 * 20);
    assert!(trench.iter().all(|&p| {
        state(&app, p) == Some(BuildState::Blueprint) && get::<Raising>(app.world(), p).is_some()
    }));
}

#[test]
fn a_tower_takes_one_company_outranges_the_field_and_lets_them_out() {
    let mut app = field();
    let tower = piece(&mut app, 1, BuildingKind::Tower, t(30, 30), 0, 1);
    let (a, b) = (
        company(&mut app, 1, CompanyKind::Crossbows, t(28, 28)),
        company(&mut app, 1, CompanyKind::Crossbows, t(34, 34)),
    );
    order(&mut app, 1, a, Task::Occupy, tower, t(30, 30));
    let housed = |app: &App, id| {
        commands::men_of(app.world(), id).iter().filter(|m| app.world().get::<Housed>(m.1).is_some()).count()
    };
    until(&mut app, 400, "the garrison", |x| housed(x, a) == 12);
    order(&mut app, 1, b, Task::Occupy, tower, t(30, 30));
    run(&mut app, 200);
    assert_eq!(housed(&app, b), 0, "two companies in a tower for one");
    let foe = company(&mut app, 2, CompanyKind::Archers, t(43, 31));
    let reach = company_def(CompanyKind::Crossbows).range;
    let near = bodies(&app, foe).iter().map(|m| dist(m.pos, t(31, 31).centre())).min().unwrap();
    assert!(near > reach + Fx::ONE, "the test stands too near to show anything");
    let health = |app: &App| commands::men_of(app.world(), foe).iter().map(|m| hp(app, m.0)).sum::<i32>();
    let fresh = health(&app);
    run(&mut app, 200);
    assert!(health(&app) < fresh);
    order(&mut app, 1, a, Task::March, 0, t(20, 20));
    run(&mut app, 400);
    assert_eq!(housed(&app, a), 0);
    assert!(bodies(&app, a).iter().all(|m| dist(m.pos, t(20, 20).centre()) < 5));
}

#[test]
fn an_engine_rides_only_where_the_wall_is_broad() {
    let mut app = field();
    let tower = t(23 - wide(BuildingKind::GreatTower), 30);
    piece(&mut app, 1, BuildingKind::GreatTower, tower, 0, 1);
    for x in 23..34 {
        for y in 30..33 {
            piece(&mut app, 1, BuildingKind::Wall, t(x, y), 0, 1);
        }
        piece(&mut app, 1, BuildingKind::Wall, t(x, 40), 0, 1);
    }
    run(&mut app, 1);
    let works = app.world().resource::<Works>();
    let engine = |a, b| works.may_step(0, a, b, true);
    assert!(engine((tower.step(-1, 1), G), (tower.step(0, 1), W)), "no way up the great tower");
    assert!(engine((t(22, 31), W), (t(23, 31), W)) && engine((t(23, 31), W), (t(24, 31), W)));
    assert!(!works.may_stand(0, t(28, 30), W, true) && !works.may_stand(0, t(28, 40), W, true));
    assert!(works.may_stand(0, t(28, 40), W, false));
}

#[test]
fn a_piece_under_fire_is_not_mended() {
    let mut app = field();
    let wall = piece(&mut app, 1, BuildingKind::Wall, t(30, 30), 0, 2);
    let ram = company(&mut app, 2, CompanyKind::Ram, t(29, 30));
    assert!(systems::may_mend(app.world(), wall));
    order(&mut app, 2, ram, Task::Attack, wall, t(30, 30));
    until(&mut app, 200, "a blow", |a| hp(a, wall) < 700);
    assert!(!systems::may_mend(app.world(), wall));
    order(&mut app, 2, ram, Task::March, 0, t(10, 40));
    run(&mut app, 40);
    let low = hp(&app, wall);
    run(&mut app, systems::REST_BEFORE_MENDING - 60);
    assert_eq!(hp(&app, wall), low, "settlers mended a wall that was struck a moment ago");
    run(&mut app, 60);
    assert!(systems::may_mend(app.world(), wall));
    until(&mut app, 2000, "settlers to mend the wall", |a| hp(a, wall) > low);
}

/// Player 1's camp in the field with one company in it and three round it.
fn keep_of(app: &mut App, player: u64) -> u64 {
    let mut all = app.world_mut().query::<(&GameId, &Owner, &Building)>();
    let keep = all.iter(app.world()).find(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep);
    keep.expect("a seat has a Keep").0.0
}

#[test]
fn a_keep_is_carried_by_storm_once_its_defenders_are_beaten() {
    // How long the storm takes, or `None` while the Keep holds after five minutes.
    let stormed = |kind: CompanyKind, inside: usize| {
        let mut app = field();
        let keep = keep_of(&mut app, 1);
        let at = Tile::under(get::<Building>(app.world(), keep).unwrap().centre());
        for _ in 0..inside {
            let guard = company(&mut app, 1, CompanyKind::Sergeants, at.step(3, 0));
            order(&mut app, 1, guard, Task::Occupy, keep, at);
        }
        run(&mut app, 200);
        for n in 0..2 {
            let id = company(&mut app, 2, kind, at.step(4, 3 * n));
            order(&mut app, 2, id, Task::Attack, keep, at);
        }
        let lords = app.world_mut().query::<(&Owner, &Commander)>();
        let free = |app: &App| lords.iter_manual(app.world()).any(|(o, c)| o.0 == 1 && c.fate == Fate::Free);
        let mut told = (0, 0);
        let took = (0..300 * 20).find(|_| {
            run(&mut app, 1);
            for e in &app.world().resource::<Chronicle>().0 {
                match *e {
                    Event::DoorsTried { place, by: 2 } if place == keep => told.0 += 1,
                    Event::Stormed { place, from: 1, by: 2 } if place == keep => told.1 += 1,
                    _ => {}
                }
            }
            let lost = get::<Owner>(app.world(), keep) == Some(&Owner(2));
            assert_eq!(free(&app), !lost, "the lord of the Keep is taken with it, and not before");
            lost
        });
        if took.is_some() {
            assert_eq!(told, (1, 1), "the storm was not told once at either end");
            assert!(state(&app, keep) == Some(BuildState::Standing) && get::<Mine>(app.world(), keep).is_none());
        }
        took
    };
    let empty = stormed(CompanyKind::SpearGuard, 0).expect("nobody was there to stop them");
    assert!((60 * 20..120 * 20).contains(&empty), "an empty Keep held for {empty} ticks");
    let riders = stormed(CompanyKind::Mamluks, 0).expect("riders get in as well");
    assert!(riders > empty * 5 / 4, "{riders} ticks for riders and {empty} for men on foot");
    let held = stormed(CompanyKind::SpearGuard, 1);
    assert!(held.is_none_or(|h| h > empty * 3 / 2), "a garrison bought no time: {held:?} against {empty}");
    assert_eq!(stormed(CompanyKind::SpearGuard, 2), None, "two companies could not hold a Keep against two");
}

fn beset() -> (App, u64, u64, Vec<u64>) {
    let mut app = field();
    let camp = piece(&mut app, 1, BuildingKind::Camp, t(31, 31), 0, 1);
    let wall = piece(&mut app, 1, BuildingKind::Wall, t(36, 31), 0, 1);
    let inside = company(&mut app, 1, CompanyKind::Sergeants, t(32, 30));
    order(&mut app, 1, inside, Task::Occupy, camp, t(32, 32));
    let mut ring = Vec::new();
    for at in [t(24, 28), t(32, 23), t(40, 28), t(26, 38), t(38, 38), t(32, 41)] {
        ring.push(company(&mut app, 2, CompanyKind::SpearGuard, at));
    }
    (app, camp, wall, ring)
}

#[test]
fn a_place_cut_off_may_be_offered_terms_and_changes_hands_whole() {
    let (mut app, camp, wall, _) = beset();
    run(&mut app, 60);
    assert!(get::<Siege>(app.world(), camp).is_some_and(|s| s.by == 2), "nobody noticed the siege");
    assert_eq!(
        ask(&mut app, 2, C::OfferTerms { place: camp }),
        Err(Why::NotNow),
        "terms before a minute was up"
    );
    run(&mut app, 60 * 20);
    ask(&mut app, 2, C::OfferTerms { place: camp }).unwrap();
    let garrison = companies_of(&mut app, 1).len();
    ask(&mut app, 1, C::AnswerTerms { place: camp, accept: true }).unwrap();
    run(&mut app, 40);
    assert_eq!(get::<Owner>(app.world(), camp), Some(&Owner(2)));
    assert_eq!(get::<Owner>(app.world(), wall), Some(&Owner(2)), "the walls stayed behind with the loser");
    assert_eq!(hp(&app, camp), 700, "it did not change hands whole");
    assert_eq!(companies_of(&mut app, 1).len(), garrison, "the garrison did not march out");
    run(&mut app, 900);
    let last = *companies_of(&mut app, 1).last().unwrap();
    let home = t(6, 6).centre();
    assert!(bodies(&app, last).iter().all(|b| dist(b.pos, home) < 12), "it did not reach its own store");
}

#[test]
fn silence_refuses_and_a_broken_ring_ends_the_siege() {
    let (mut app, camp, _, ring) = beset();
    run(&mut app, 62 * 20);
    ask(&mut app, 2, C::OfferTerms { place: camp }).unwrap();
    run(&mut app, 32 * 20);
    assert!(matches!(get::<Siege>(app.world(), camp).unwrap().terms, Terms::Refused { .. }));
    assert_eq!(ask(&mut app, 2, C::OfferTerms { place: camp }), Err(Why::NotNow));
    for id in &ring[..4] {
        order(&mut app, 2, *id, Task::March, 0, t(57, 48));
    }
    run(&mut app, 30 * 20);
    assert!(get::<Siege>(app.world(), camp).is_none(), "a siege with a gap in it");
}

fn companies_of(app: &mut App, player: u64) -> Vec<u64> {
    let w = app.world_mut();
    let mut q = w.query_filtered::<(&GameId, &Owner), bevy_ecs::query::With<Company>>();
    let mut ids: Vec<u64> = q.iter(w).filter(|(_, o)| o.0 == player).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn a_line_that_shuts_the_keep_in_is_noticed() {
    let app = field();
    let mut line = placement::line_tiles(&[t(0, 12), t(12, 12), t(12, 0)], 1);
    assert!(systems::seals_in(app.world(), 1, &line, 20));
    line.retain(|&p| p != t(12, 6));
    assert!(!systems::seals_in(app.world(), 1, &line, 20));
}

#[test]
fn two_machines_playing_one_siege_agree_on_every_tick() {
    let begin = || {
        let mut app = field();
        let wall = ring(&mut app, 1);
        piece(&mut app, 1, BuildingKind::Tower, t(26 - wide(BuildingKind::Tower), 24), 0, 1);
        let gate = app.world().resource::<Works>().cell(t(38, 32)).unwrap().id;
        for x in 28..36 {
            piece(&mut app, 1, BuildingKind::PitchTrench, t(x, 22), 0, 1);
        }
        let guard = company(&mut app, 1, CompanyKind::Crossbows, t(32, 32));
        order(&mut app, 1, guard, Task::Occupy, wall[9], t(26, 30));
        let kinds = [
            CompanyKind::Ram,
            CompanyKind::Mangonel,
            CompanyKind::SpearGuard,
            CompanyKind::Naffatun,
            CompanyKind::SpearGuard,
        ];
        let host: Vec<u64> =
            kinds.iter().enumerate().map(|(n, &k)| company(&mut app, 2, k, t(43 + n as i32, 30))).collect();
        for &id in &host[..3] {
            order(&mut app, 2, id, Task::Attack, gate, t(38, 32));
        }
        order(&mut app, 2, host[4], Task::Occupy, wall[20], t(38, 28));
        app
    };
    let (mut a, mut b) = (begin(), begin());
    let (mut fell, mut hurt) = (false, false);
    for n in 0..2400 {
        run(&mut a, 1);
        run(&mut b, 1);
        let hash = |app: &App| app.world().resource::<StateHash>().0;
        assert_eq!(hash(&a), hash(&b), "parted at tick {n}");
        fell |= a.world().resource::<Chronicle>().0.iter().any(|e| matches!(e, Event::Razed { .. }));
        hurt |= a.world().resource::<Chronicle>().0.iter().any(|e| matches!(e, Event::Shot { .. }));
    }
    assert!(fell && hurt, "nothing happened in this siege");
}

fn inside(app: &App, company: u64) -> Vec<u64> {
    let mut hosts: Vec<u64> =
        commands::men_of(app.world(), company).iter().map(|m| app.world().get::<Housed>(m.1).map_or(0, |h| h.host)).collect();
    hosts.dedup();
    hosts
}

#[test]
fn a_company_leaves_the_keep_by_the_sally_port_and_comes_home_by_it() {
    let mut app = field();
    let keep = keep_of(&mut app, 1);
    let at = get::<Building>(app.world(), keep).unwrap().centre();
    let mouth = t(30, 12);
    let port = piece(&mut app, 1, BuildingKind::Postern, mouth, 1, 1);
    let guard = company(&mut app, 1, CompanyKind::Levy, t(14, 14));
    order(&mut app, 1, guard, Task::Occupy, keep, Tile::under(at));
    until(&mut app, 600, "they are in the Keep", |x| inside(x, guard) == [keep]);

    order(&mut app, 1, guard, Task::Occupy, port, mouth);
    until(&mut app, 20, "they go under", |x| inside(x, guard) == [port]);
    // Called back half way, they still have to come out first.
    let under = get::<Passage>(app.world(), port).unwrap();
    assert!(under.until > under.began + 5 * TICKS_PER_SECOND && !under.inward);
    run(&mut app, 40);
    assert_eq!(ask(&mut app, 1, C::Unload { host: port, to: at }), Err(Why::NotNow));
    until(&mut app, 1200, "they come out", |x| inside(x, guard) == [0]);
    assert!(bodies(&app, guard).iter().all(|m| dist(m.pos, mouth.centre()) < 5));
    assert!(get::<Passage>(app.world(), port).is_none());
    run(&mut app, 200);
    assert_eq!(inside(&app, guard), [0], "they went straight back in");

    order(&mut app, 1, guard, Task::Occupy, port, mouth);
    until(&mut app, 2400, "they are home", |x| inside(x, guard) == [keep]);
    run(&mut app, 100);
    assert_eq!(inside(&app, guard), [keep]);
}

#[test]
fn an_order_given_under_the_ground_is_carried_out_at_the_far_end() {
    let mut app = field();
    let keep = keep_of(&mut app, 1);
    let at = get::<Building>(app.world(), keep).unwrap().centre();
    let mouth = t(30, 12);
    let port = piece(&mut app, 1, BuildingKind::Postern, mouth, 1, 1);
    let guard = company(&mut app, 1, CompanyKind::Levy, t(14, 14));
    order(&mut app, 1, guard, Task::Occupy, keep, Tile::under(at));
    until(&mut app, 600, "they are in the Keep", |x| inside(x, guard) == [keep]);
    order(&mut app, 1, guard, Task::Occupy, port, mouth);
    until(&mut app, 20, "they go under", |x| inside(x, guard) == [port]);
    order(&mut app, 1, guard, Task::March, 0, t(40, 20));
    assert_eq!(inside(&app, guard), [port]);
    until(&mut app, 2400, "they march on", |x| bodies(x, guard).iter().all(|m| dist(m.pos, t(40, 20).centre()) < 5));
}

#[test]
fn an_enemy_finds_a_sally_port_only_by_walking_onto_it() {
    let mut app = field();
    let port = piece(&mut app, 1, BuildingKind::Postern, t(30, 30), 1, 1);
    let scouts = company(&mut app, 2, CompanyKind::Levy, t(38, 30));
    run(&mut app, 60);
    let known = |app: &App| app.world().resource::<Vision>().0[1].memory.iter().any(|m| m.id == port);
    assert!(!known(&app), "seen from eight tiles off");
    order(&mut app, 2, scouts, Task::March, 0, t(31, 30));
    until(&mut app, 600, "they stumble on it", known);
}

#[test]
fn nobody_shoots_from_under_the_ground() {
    let mut app = field();
    let keep = keep_of(&mut app, 1);
    let at = get::<Building>(app.world(), keep).unwrap().centre();
    let mouth = t(40, 12);
    let port = piece(&mut app, 1, BuildingKind::Postern, mouth, 1, 1);
    let bows = company(&mut app, 1, CompanyKind::Crossbows, t(14, 14));
    order(&mut app, 1, bows, Task::Occupy, keep, Tile::under(at));
    until(&mut app, 600, "they are in the Keep", |x| inside(x, bows) == [keep]);
    order(&mut app, 1, bows, Task::Occupy, port, mouth);
    until(&mut app, 20, "they go under", |x| inside(x, bows) == [port]);
    let foe = company(&mut app, 2, CompanyKind::Levy, t(44, 14));
    let health = |app: &App| commands::men_of(app.world(), foe).iter().map(|m| hp(app, m.0)).sum::<i32>();
    let fresh = health(&app);
    while inside(&app, bows) == [port] && get::<Passage>(app.world(), port).is_some() {
        run(&mut app, 1);
        assert!(get::<Passage>(app.world(), port).is_none() || health(&app) == fresh, "shot from the passage");
    }
    until(&mut app, 400, "and once out they shoot", |x| health(x) < fresh);
}

#[test]
fn a_company_called_back_with_half_of_it_through_the_door_keeps_its_ranks() {
    let mut app = field();
    let keep = keep_of(&mut app, 1);
    let at = get::<Building>(app.world(), keep).unwrap().centre();
    let guard = company(&mut app, 1, CompanyKind::Sergeants, t(14, 14));
    for _ in 0..4 {
        order(&mut app, 1, guard, Task::Occupy, keep, Tile::under(at));
        until(&mut app, 600, "some are in", |x| bodies_in(x, guard) > 0);
        assert!(bodies_in(&app, guard) < commands::men_of(app.world(), guard).len());
        run(&mut app, 12);
        order(&mut app, 1, guard, Task::March, 0, t(16, 14));
        until(&mut app, 600, "all are out", |x| bodies_in(x, guard) == 0);
        run(&mut app, 60);
    }
}

fn bodies_in(app: &App, company: u64) -> usize {
    commands::men_of(app.world(), company).iter().filter(|m| app.world().get::<Housed>(m.1).is_some()).count()
}

#[test]
fn whoever_takes_a_keep_still_lives_in_his_own() {
    let mut app = field();
    let (mine, his) = (keep_of(&mut app, 1), keep_of(&mut app, 2));
    for (winner, own, won) in [(1, mine, his), (2, his, mine)] {
        let e = entity(app.world(), won).unwrap();
        app.world_mut().entity_mut(e).insert(Owner(winner));
        assert_eq!(commands::home_keep(app.world(), winner).map(|k| k.0), Some(own));
        app.world_mut().entity_mut(e).insert(Owner(3 - winner));
    }
    let e = entity(app.world(), mine).unwrap();
    app.world_mut().entity_mut(e).insert(Owner(2));
    assert!(commands::home_keep(app.world(), 1).is_none());
}
