//! Marching and fighting where there are walls.

use crate::common::*;
use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::*;

/// A closed square of low wall, its corners at (24, 24) and (36, 36), with a gate
/// in its west side at (24, 30) and a stair inside its east.
fn castle(app: &mut App) -> u64 {
    let gate = build(app, 1, BuildingKind::Gatehouse, (24, 30), 1);
    for n in 24..=36 {
        for at in [(n, 24), (n, 36), (24, n), (36, n)] {
            if app.world().resource::<Works>().cell(Tile::new(at.0, at.1)).is_none() {
                build(app, 1, BuildingKind::Wall, at, 0);
            }
        }
    }
    build(app, 1, BuildingKind::Stair, (35, 28), 3);
    tick(app, 1);
    gate
}

fn piece(app: &App, at: (i32, i32)) -> u64 {
    app.world().resource::<Works>().cell(Tile::new(at.0, at.1)).unwrap().id
}

fn against(app: &mut App, player: u64, company: u64, task: Task, at: (i32, i32)) {
    let intent = Intent { subject: piece(app, at), ..Intent::to(task, Tile::new(at.0, at.1).centre()) };
    give(app, player, PlayerCommand::Order { companies: vec![company], intent, queued: false });
}

fn bodies(app: &App, company: u64) -> Vec<Body> {
    let men = commands::men_of(app.world(), company);
    men.iter().map(|m| *app.world().get::<Body>(m.1).unwrap()).collect()
}

fn aloft(app: &App, company: u64) -> usize {
    bodies(app, company).iter().filter(|b| b.layer == Layer::Walkway).count()
}

fn inside(app: &App, company: u64) -> usize {
    let within = |v: Fx| v > Fx::from_num(25) && v < Fx::from_num(36);
    bodies(app, company).iter().filter(|b| b.layer == Layer::Ground && within(b.pos.x) && within(b.pos.y)).count()
}

fn hp(app: &App, company: u64) -> i32 {
    commands::men_of(app.world(), company).iter().map(|m| app.world().get::<Health>(m.1).unwrap().hp).sum()
}

#[test]
fn men_told_to_go_in_wait_outside_until_the_wall_is_down() {
    let mut app = meadow(70);
    castle(&mut app);
    let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (44, 32), 8);
    send(&mut app, 2, &[foe], Task::March, (30, 32));
    tick(&mut app, 300);
    assert_eq!((inside(&app, foe), aloft(&app, foe)), (0, 0), "they walked through a wall");
    let wall = piece(&app, (36, 32));
    get_mut::<Health>(app.world_mut(), wall).unwrap().hp = 1;
    let ram = raise(&mut app, 2, CompanyKind::Ram, (38, 32), 8);
    against(&mut app, 2, ram, Task::Attack, (36, 32));
    tick(&mut app, 700);
    assert_eq!(part::<Building>(&app, wall).state, BuildState::Rubble);
    assert_eq!(inside(&app, foe), strength(&app, foe), "nobody told them twice, and nobody should have to");
}

#[test]
fn a_barred_gate_holds_back_its_own_side_until_it_is_unbarred() {
    let mut app = meadow(70);
    let gate = castle(&mut app);
    ask(&mut app, 1, PlayerCommand::SetGate { building: gate, stance: GateStance::Shut }).unwrap();
    let horse = raise(&mut app, 1, CompanyKind::Turcopoles, (14, 30), 0);
    send(&mut app, 1, &[horse], Task::March, (30, 30));
    tick(&mut app, 300);
    assert_eq!((inside(&app, horse), aloft(&app, horse)), (0, 0), "in at a barred gate, or over it on horseback");
    ask(&mut app, 1, PlayerCommand::SetGate { building: gate, stance: GateStance::Auto }).unwrap();
    send(&mut app, 1, &[horse], Task::March, (30, 31));
    tick(&mut app, 400);
    assert_eq!(inside(&app, horse), strength(&app, horse));
}

#[test]
fn a_company_goes_up_its_ladder_and_down_into_the_yard() {
    let mut app = meadow(70);
    castle(&mut app);
    let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (46, 32), 8);
    against(&mut app, 2, foe, Task::Occupy, (36, 32));
    let mut most = 0;
    for _ in 0..3000 {
        tick(&mut app, 1);
        most = most.max(aloft(&app, foe));
    }
    assert_eq!(most, strength(&app, foe), "the wall was not taken");
    send(&mut app, 2, &[foe], Task::March, (30, 32));
    tick(&mut app, 900);
    assert_eq!(inside(&app, foe), strength(&app, foe), "they did not come down by the stair within: {:?} {:?}", bodies(&app, foe), part::<Route>(&app, foe));
}

#[test]
fn who_has_taken_a_wall_by_ladder_gets_down_within_though_there_is_no_stair() {
    let mut app = meadow(70);
    castle(&mut app);
    let stair = piece(&app, (35, 28));
    let e = entity(app.world(), stair).unwrap();
    app.world_mut().entity_mut(e).despawn();
    let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (46, 32), 8);
    against(&mut app, 2, foe, Task::Occupy, (36, 32));
    tick(&mut app, 3000);
    assert_eq!(aloft(&app, foe), strength(&app, foe), "the wall was not taken");
    send(&mut app, 2, &[foe], Task::March, (30, 32));
    tick(&mut app, 900);
    assert_eq!(inside(&app, foe), strength(&app, foe), "{:?}", part::<Route>(&app, foe));
}

#[test]
fn a_plain_march_onto_ones_own_wall_mans_it_from_without_and_within() {
    for from in [(30, 32), (16, 30)] {
        let mut app = meadow(70);
        castle(&mut app);
        let id = raise(&mut app, 1, CompanyKind::Crossbows, from, 0);
        send(&mut app, 1, &[id], Task::March, (36, 31));
        tick(&mut app, 700);
        assert_eq!(aloft(&app, id), strength(&app, id), "sent from {from:?}");
    }
}

#[test]
fn men_called_back_as_they_leave_a_wall_still_come_down_from_it() {
    for (y, wait) in [27, 28, 32, 33].into_iter().flat_map(|y| [5, 10, 15, 20, 30, 40].map(|w| (y, w))) {
        let mut app = meadow(70);
        castle(&mut app);
        let id = raise(&mut app, 1, CompanyKind::Archers, (30, 32), 0);
        against(&mut app, 1, id, Task::Occupy, (24, y));
        tick(&mut app, 700);
        assert!(aloft(&app, id) > 8, "at {y}");
        send(&mut app, 1, &[id], Task::March, (30, 32));
        tick(&mut app, wait);
        send(&mut app, 1, &[id], Task::March, (14, 28));
        tick(&mut app, 700);
        assert_eq!(aloft(&app, id), 0, "from {y} after {wait}: {:?}", part::<Route>(&app, id));
    }
}

#[test]
fn bows_and_engines_sent_against_a_wall_stop_within_range_of_it() {
    for kind in [CompanyKind::Archers, CompanyKind::Mangonel] {
        let mut app = meadow(70);
        castle(&mut app);
        let id = raise(&mut app, 2, kind, (60, 32), 8);
        against(&mut app, 2, id, Task::Attack, (36, 32));
        tick(&mut app, 700);
        let range = company_def(kind).range;
        let wall = Tile::new(36, 32).centre();
        let near = bodies(&app, id).iter().map(|b| dist(b.pos, wall)).min().unwrap();
        assert!(near <= range && near > range - fx!("3"), "{kind:?} stands {near} away");
        assert!(part::<Route>(&app, id).arrived);
    }
}

#[test]
fn arrows_do_not_pass_through_a_wall_but_fly_down_from_it() {
    let lost = |up: bool| {
        let mut app = meadow(70);
        castle(&mut app);
        let bows = raise(&mut app, 1, CompanyKind::Crossbows, (33, 31), 0);
        if up {
            against(&mut app, 1, bows, Task::Occupy, (36, 31));
            tick(&mut app, 500);
            assert_eq!(aloft(&app, bows), 12);
        }
        let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (40, 31), 8);
        let whole = hp(&app, foe);
        tick(&mut app, 200);
        whole - hp(&app, foe)
    };
    assert_eq!(lost(false), 0);
    assert!(lost(true) > 0);
}

#[test]
fn men_who_stand_before_a_wall_have_mantlets_and_men_on_the_move_have_none() {
    let mut app = meadow(70);
    let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (40, 31), 8);
    tick(&mut app, 20);
    let shelter = |app: &App, from| systems::shelter(app.world(), foe, from);
    assert!(shelter(&app, Layer::Walkway) > Fx::ZERO);
    assert_eq!(shelter(&app, Layer::Ground), Fx::ZERO, "a mantlet is no use in the open field");
    send(&mut app, 2, &[foe], Task::March, (20, 31));
    tick(&mut app, 20);
    assert_eq!(shelter(&app, Layer::Walkway), Fx::ZERO);
}

#[test]
fn whoever_has_no_life_left_is_buried_whatever_took_it() {
    let mut app = meadow(70);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (30, 30), 0);
    tick(&mut app, 4);
    let lost = part::<Tally>(&app, 1).lost;
    let men = commands::men_of(app.world(), id);
    for (_, e) in &men[..3] {
        app.world_mut().get_mut::<Health>(*e).unwrap().hp = 0;
    }
    tick(&mut app, 4);
    assert_eq!(strength(&app, id), men.len() - 3);
    assert_eq!(part::<Tally>(&app, 1).lost, lost + 3);
}

#[test]
fn a_broken_garrison_rallies_behind_its_walls() {
    let rallied = |walls: bool| {
        let mut app = meadow(70);
        build(&mut app, 1, BuildingKind::Store, (29, 29), 0);
        if walls {
            castle(&mut app);
        }
        let ours = raise(&mut app, 1, CompanyKind::Sergeants, (30, 33), 0);
        raise(&mut app, 2, CompanyKind::Ram, (39, 33), 8);
        raise(&mut app, 2, CompanyKind::Levy, (42, 33), 8);
        *get_mut::<Nerve>(app.world_mut(), ours).unwrap() =
            Nerve { now: Fx::ZERO, broken: true, ..part::<Nerve>(&app, ours) };
        tick(&mut app, 1600);
        !part::<Nerve>(&app, ours).broken
    };
    assert!(rallied(true), "they cower in a sound castle");
    assert!(!rallied(false), "they rallied in the face of the enemy");
}

#[test]
fn a_stone_that_lands_at_the_foot_of_a_wall_spares_the_men_on_it() {
    let mut app = meadow(70);
    castle(&mut app);
    let bows = raise(&mut app, 1, CompanyKind::Crossbows, (33, 31), 0);
    against(&mut app, 1, bows, Task::Occupy, (36, 31));
    tick(&mut app, 500);
    assert_eq!(aloft(&app, bows), 12);
    // Friends of the engine crowd under the wall and are its only mark.
    let engine = raise(&mut app, 1, CompanyKind::Mangonel, (27, 31), 0);
    let foe = raise(&mut app, 2, CompanyKind::Levy, (37, 31), 8);
    let (ours, theirs) = (hp(&app, bows), hp(&app, foe));
    let mut shots = 0;
    for _ in 0..600 {
        tick(&mut app, 1);
        let chronicle = &app.world().resource::<Chronicle>().0;
        shots += chronicle.iter().filter(|e| matches!(e, Event::Shot { by, .. } if *by == engine)).count();
    }
    assert!(shots > 0 && hp(&app, foe) < theirs);
    assert_eq!(hp(&app, bows), ours, "the engine hit its own men on the wall");
}

#[test]
fn a_host_waiting_at_a_closed_castle_goes_in_by_the_gate_that_opens() {
    let mut app = meadow(70);
    let gate = castle(&mut app);
    ask(&mut app, 1, PlayerCommand::SetGate { building: gate, stance: GateStance::Shut }).unwrap();
    let ours = raise(&mut app, 1, CompanyKind::Knights, (12, 30), 0);
    send(&mut app, 1, &[ours], Task::March, (30, 30));
    tick(&mut app, 400);
    assert_eq!(inside(&app, ours), 0);
    // Nobody repeats the order.
    ask(&mut app, 1, PlayerCommand::SetGate { building: gate, stance: GateStance::Open }).unwrap();
    tick(&mut app, 400);
    assert_eq!(inside(&app, ours), strength(&app, ours), "{:?}", part::<Route>(&app, ours));
}

fn five(app: &mut App, player: u64, x: i32) -> Vec<u64> {
    use CompanyKind::*;
    let kinds = [SpearGuard, SpearGuard, SpearGuard, Archers, SpearGuard];
    kinds.iter().zip([18, 25, 32, 39, 46]).map(|(&k, y)| raise(app, player, k, (x, y), 8)).collect()
}

#[test]
fn everybody_ordered_through_a_breach_stands_inside() {
    for at in [(30, 30), (33, 34), (34, 32)] {
        let mut app = meadow(70);
        castle(&mut app);
        for y in [31, 32, 33] {
            let id = piece(&app, (36, y));
            get_mut::<Building>(app.world_mut(), id).unwrap().state = BuildState::Rubble;
        }
        tick(&mut app, 1);
        let host = five(&mut app, 2, 46);
        let intent = Intent::to(Task::March, Tile::new(at.0, at.1).centre());
        let ghost = commands::stations(app.world(), 2, host.clone(), &intent).unwrap();
        send(&mut app, 2, &host, Task::March, at);
        tick(&mut app, 900);
        for &id in &host {
            let place = ghost.iter().find(|(m, _)| m.id == id).unwrap().1.at;
            assert_eq!(part::<Orders>(&app, id).now.at, place, "the ghost showed another place");
            let out: Vec<V2> = bodies(&app, id).iter().map(|b| b.pos).filter(|p| p.x >= fx!("36") || p.x <= fx!("25") || p.y >= fx!("36") || p.y <= fx!("25")).collect();
            assert!(out.is_empty(), "ordered to {at:?}, {:?} at {:?}, outside {out:?}", part::<Company>(&app, id).kind, part::<Route>(&app, id));
        }
    }
}

/// Men on the ground who stand in one another.
fn crowded(app: &App, host: &[u64]) -> usize {
    let all: Vec<V2> =
        host.iter().flat_map(|&id| bodies(app, id)).filter(|b| b.layer == Layer::Ground).map(|b| b.pos).collect();
    let near = |a: usize| (0..all.len()).any(|b| b != a && dist(all[a], all[b]) < company_def(CompanyKind::SpearGuard).radius * fx!("1.5"));
    (0..all.len()).filter(|&a| near(a)).count()
}

#[test]
fn companies_sent_at_one_wall_each_take_a_stretch_of_it() {
    for together in [true, false] {
        let mut app = meadow(70);
        castle(&mut app);
        let host: Vec<u64> =
            [22, 30, 38].iter().map(|&y| raise(&mut app, 2, CompanyKind::SpearGuard, (46, y), 8)).collect();
        if together {
            let intent = Intent { subject: piece(&app, (36, 30)), ..Intent::to(Task::Occupy, Tile::new(36, 30).centre()) };
            give(&mut app, 2, PlayerCommand::Order { companies: host.clone(), intent, queued: false });
        } else {
            for &id in &host {
                against(&mut app, 2, id, Task::Occupy, (36, 30));
                tick(&mut app, 3);
            }
        }
        let mut squeezed = 0;
        for t in 0..3400 {
            tick(&mut app, 1);
            // From when they have come up until the last is over the wall. Two
            // who meet on the stair may brush past, but nobody stays like that.
            if t > 200 && t % 50 == 0 {
                let n = crowded(&app, &host);
                squeezed = if n > 5 { squeezed + 1 } else { 0 };
                assert!(squeezed < 2, "{n} of 42 stand in each other at {t}, together {together}");
            }
        }
        for &id in &host {
            assert!(aloft(&app, id) + inside(&app, id) >= 10, "{:?}", part::<Orders>(&app, id).now);
        }
    }
}

#[test]
fn companies_that_dig_at_one_wall_stand_beside_each_other() {
    let mut app = meadow(70);
    castle(&mut app);
    let host: Vec<u64> =
        [26, 32, 38].iter().map(|&y| raise(&mut app, 2, CompanyKind::SpearGuard, (46, y), 8)).collect();
    for &id in &host {
        against(&mut app, 2, id, Task::Attack, (36, 32));
    }
    tick(&mut app, 400);
    let n = crowded(&app, &host);
    assert!(n <= 3, "{n} of 36 stand in each other");
}

#[test]
fn bows_sent_at_a_wall_from_a_column_form_up_before_they_shoot() {
    let mut app = meadow(70);
    castle(&mut app);
    let guard = raise(&mut app, 1, CompanyKind::Crossbows, (33, 31), 0);
    against(&mut app, 1, guard, Task::Occupy, (36, 31));
    tick(&mut app, 500);
    let bows = raise(&mut app, 2, CompanyKind::Archers, (56, 31), 8);
    let column = Intent { shape: Shape::Column, ..Intent::to(Task::March, Tile::new(50, 31).centre()) };
    give(&mut app, 2, PlayerCommand::Order { companies: vec![bows], intent: column, queued: false });
    tick(&mut app, 100);
    against(&mut app, 2, bows, Task::Attack, (36, 31));
    let mut shots = 0;
    for _ in 0..500 {
        tick(&mut app, 1);
        let ours = |e: &&Event| matches!(e, Event::Shot { by, .. } if *by == bows);
        let now = app.world().resource::<Chronicle>().0.iter().filter(ours).count();
        shots += now;
        if now > 0 {
            let y: Vec<Fx> = bodies(&app, bows).iter().map(|b| b.pos.y).collect();
            let front = *y.iter().max().unwrap() - *y.iter().min().unwrap();
            assert!(front > fx!("2"), "they shoot in a column {front} wide");
        }
    }
    assert!(shots > 20, "{shots} shots");
}

#[test]
fn one_ram_left_alone_opens_a_gate_in_two_minutes_or_so() {
    let mut app = meadow(70);
    let gate = castle(&mut app);
    let ram = raise(&mut app, 2, CompanyKind::Ram, (20, 30), 0);
    against(&mut app, 2, ram, Task::Attack, (24, 30));
    let mut first = None;
    for t in 0..6000 {
        tick(&mut app, 1);
        let hp = part::<Health>(&app, gate);
        if hp.hp < hp.max {
            first = first.or(Some(t));
        }
        if part::<Building>(&app, gate).state == BuildState::Rubble {
            let secs = (t - first.unwrap()) / 20;
            assert!((90..=180).contains(&secs), "{secs} s");
            return;
        }
    }
    panic!("the gate still stands: {:?}", part::<Health>(&app, gate));
}
