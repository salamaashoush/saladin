//! Ships that shoot, ram, board, burn and shut harbours.

use crate::common::*;
use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::*;

/// Land to the west, open sea to the east.
fn coast() -> App {
    let mut rows = vec![vec!['.'; 90]; 90];
    for row in &mut rows {
        row[40..].fill('~');
    }
    rows[8][8] = '1';
    rows[81][8] = '2';
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    drawn(&art.join("\n"))
}

fn at_ship(app: &mut App, player: u64, ship: u64, foe: u64) {
    let at = men(app, foe)[0].1;
    let intent = Intent { subject: foe, ..Intent::to(Task::Attack, at) };
    give(app, player, PlayerCommand::Order { companies: vec![ship], intent, queued: false });
}

/// Ticks until `done`, with everything that was told on the way.
fn until(app: &mut App, most: u64, mut done: impl FnMut(&App) -> bool) -> Option<(u64, Vec<Event>)> {
    let mut told = Vec::new();
    for n in 0..most {
        if done(app) {
            return Some((n, told));
        }
        tick(app, 1);
        told.extend(app.world().resource::<Chronicle>().0.iter().cloned());
    }
    None
}

fn owner(app: &App, id: u64) -> Option<u64> {
    get::<Owner>(app.world(), id).map(|o| o.0)
}

fn load(app: &mut App, company: u64, ship: u64) {
    for (_, e) in commands::men_of(app.world(), company) {
        app.world_mut().entity_mut(e).insert(Housed { host: ship });
    }
}

#[test]
fn a_galley_sent_at_a_barge_rams_her_and_she_goes_down_or_changes_hands() {
    let mut app = coast();
    let galley = raise(&mut app, 1, CompanyKind::Galley, (50, 40), 0);
    let barge = raise(&mut app, 2, CompanyKind::Barge, (66, 40), 0);
    at_ship(&mut app, 1, galley, barge);
    let (_, told) = until(&mut app, 1200, |a| owner(a, barge) != Some(2)).expect("the barge got away");
    assert!(told.iter().any(|e| matches!(e, Event::Rammed { by, .. } if *by == galley)), "she never used her ram");
}

#[test]
fn men_go_aboard_a_ship_that_lies_nearer_a_rock_than_the_shore() {
    let mut rows = vec![vec!['.'; 90]; 90];
    for row in &mut rows {
        row[40..].fill('~');
    }
    (rows[8][8], rows[81][8], rows[40][43]) = ('1', '2', '.');
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let mut app = drawn(&art.join("\n"));
    let barge = raise(&mut app, 1, CompanyKind::Barge, (42, 40), 0);
    let foot = raise(&mut app, 1, CompanyKind::Sergeants, (34, 40), 0);
    let aboard = Intent { subject: barge, ..Intent::to(Task::Occupy, at(42, 40)) };
    assert_eq!(ask(&mut app, 1, PlayerCommand::Order { companies: vec![foot], intent: aboard, queued: false }), Ok(()));
    let men = commands::men_of(app.world(), foot);
    until(&mut app, 600, |a| men.iter().all(|m| a.world().get::<Housed>(m.1).is_some_and(|h| h.host == barge))).expect("nobody went aboard");
}

#[test]
fn men_go_aboard_past_their_own_sea_wall() {
    let mut app = coast();
    for ty in 32..48 {
        if ty != 36 {
            build(&mut app, 1, BuildingKind::Wall, (39, ty), 0);
        }
    }
    let barge = raise(&mut app, 1, CompanyKind::Barge, (41, 40), 0);
    let foot = raise(&mut app, 1, CompanyKind::Sergeants, (32, 40), 0);
    let aboard = Intent { subject: barge, ..Intent::to(Task::Occupy, at(41, 40)) };
    assert_eq!(ask(&mut app, 1, PlayerCommand::Order { companies: vec![foot], intent: aboard, queued: false }), Ok(()));
    let men = commands::men_of(app.world(), foot);
    until(&mut app, 600, |a| men.iter().all(|m| a.world().get::<Housed>(m.1).is_some_and(|h| h.host == barge))).expect("nobody went aboard");
}

#[test]
fn soldiers_on_deck_decide_who_takes_whom() {
    let mut taken = Vec::new();
    for laden in [false, true] {
        let mut app = coast();
        let ours = raise(&mut app, 1, CompanyKind::Galley, (50, 40), 0);
        let theirs = raise(&mut app, 2, CompanyKind::Galley, (58, 40), 8);
        let foot = raise(&mut app, 1, CompanyKind::Sergeants, (30, 40), 0);
        if laden {
            load(&mut app, foot, ours);
        }
        at_ship(&mut app, 1, ours, theirs);
        let end = until(&mut app, 1600, |a| owner(a, theirs) == Some(1));
        if laden {
            assert!(end.is_some(), "a company of sergeants could not carry a deck");
            let hold = Intent::to(Task::March, at(70, 40));
            assert_eq!(ask(&mut app, 1, PlayerCommand::Order { companies: vec![theirs], intent: hold, queued: false }), Ok(()));
        }
        taken.push(end.is_some());
    }
    assert_eq!(taken, [false, true]);
}

fn at(x: i32, y: i32) -> V2 {
    Tile::new(x, y).centre()
}

#[test]
fn whoever_goes_down_with_a_ship_leaves_nothing_behind() {
    let mut app = coast();
    let barge = raise(&mut app, 2, CompanyKind::Barge, (60, 40), 0);
    let foot = raise(&mut app, 2, CompanyKind::SpearGuard, (30, 40), 0);
    load(&mut app, foot, barge);
    let fire = raise(&mut app, 1, CompanyKind::FireGalley, (54, 40), 0);
    at_ship(&mut app, 1, fire, barge);
    until(&mut app, 2400, |a| owner(a, barge).is_none()).expect("fire did not sink her");
    tick(&mut app, 5);
    assert_eq!(owner(&app, foot), None, "her cargo walks on the water");
}

#[test]
fn no_ship_is_sent_home_with_men_aboard() {
    for laden in [true, false] {
        let mut app = coast();
        for n in 0..8 {
            raise(&mut app, 1, CompanyKind::Sergeants, (4 + n * 4, 4), 0);
        }
        let party = raise(&mut app, 1, CompanyKind::Sergeants, (10, 20), 0);
        let ship = raise(&mut app, 1, CompanyKind::Barge, (50, 14), 0);
        for id in [party, ship] {
            get_mut::<Company>(app.world_mut(), id).unwrap().hired = true;
        }
        if laden {
            load(&mut app, party, ship);
            assert_eq!(ask(&mut app, 1, PlayerCommand::Disband { company: ship }), Err(Why::Laden));
        }
        get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::NONE;
        get_mut::<Policy>(app.world_mut(), 1).unwrap().tax = Tax::None;
        tick(&mut app, 10 * TICKS_PER_SECOND);
        assert_eq!(get::<Company>(app.world(), ship).is_some(), laden, "laden: {laden}");
        assert!(strength(&app, party) < 12, "the pay is short, so others go");
    }
}

#[test]
fn a_galley_off_the_beach_shoots_the_men_on_it() {
    let mut app = coast();
    let foot = raise(&mut app, 2, CompanyKind::Levy, (36, 40), 0);
    raise(&mut app, 1, CompanyKind::Galley, (43, 40), 8);
    let before = strength(&app, foot);
    tick(&mut app, 500);
    assert!(strength(&app, foot) + 3 <= before, "{} of {before} left", strength(&app, foot));
}

#[test]
fn warships_shut_a_harbour_until_one_of_its_own_comes_out() {
    let mut app = coast();
    let port = build(&mut app, 1, BuildingKind::Harbour, (37, 40), 0);
    let shut = |a: &App| get::<Blockaded>(a.world(), port).is_some();
    raise(&mut app, 2, CompanyKind::Barge, (50, 38), 0);
    tick(&mut app, 40);
    assert!(!shut(&app), "a barge shuts nothing");
    raise(&mut app, 2, CompanyKind::Galley, (52, 40), 0);
    until(&mut app, 60, shut).expect("nobody shut it");
    raise(&mut app, 1, CompanyKind::Galley, (46, 44), 0);
    until(&mut app, 60, |a| !shut(a)).expect("her own galley made no difference");
}

#[test]
fn a_fire_galley_burns_a_harbour_and_a_war_galley_cannot() {
    for (kind, burns) in [(CompanyKind::FireGalley, true), (CompanyKind::Galley, false)] {
        let mut app = coast();
        let port = build(&mut app, 2, BuildingKind::Harbour, (37, 40), 0);
        let ship = raise(&mut app, 1, kind, (52, 41), 8);
        let intent = Intent { subject: port, ..Intent::to(Task::Attack, at(38, 41)) };
        give(&mut app, 1, PlayerCommand::Order { companies: vec![ship], intent, queued: false });
        let whole = get::<Health>(app.world(), port).unwrap().hp;
        tick(&mut app, 1200);
        let hurt = get::<Health>(app.world(), port).is_none_or(|h| h.hp < whole);
        assert_eq!(hurt, burns, "{kind:?}");
    }
}

#[test]
fn ships_that_fight_lie_beside_each_other_and_not_in_each_other() {
    let mut app = coast();
    let ours = raise(&mut app, 1, CompanyKind::Galley, (50, 40), 0);
    let theirs = raise(&mut app, 2, CompanyKind::Galley, (62, 40), 8);
    at_ship(&mut app, 1, ours, theirs);
    at_ship(&mut app, 2, theirs, ours);
    let gap = |app: &App| dist(men(app, ours)[0].1, men(app, theirs)[0].1);
    until(&mut app, 400, |a| get::<Boarded>(a.world(), theirs).is_some() || get::<Boarded>(a.world(), ours).is_some())
        .expect("nobody boards");
    for _ in 0..60 {
        tick(&mut app, 1);
        assert!(gap(&app) > fx!("1.4"), "one ship lies in the other: {}", gap(&app));
    }
}
