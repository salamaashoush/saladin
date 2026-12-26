//! Sites, roads, Cause and the ways a match ends.

mod war;

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::save::{Loaded, save};
use saladin_protocol::setup::raise_company;
use saladin_protocol::Event;
use saladin_protocol::*;
use saladin_sim::cause::*;
use saladin_sim::*;
use std::sync::Arc;
use war::*;

const MINUTE: u64 = 60 * TICKS_PER_SECOND;

/// Two seats, the City between them, and what lies on player 1's side of it.
fn levant() -> Arc<GameMap> {
    Country::of('.', 200)
        .put(&[('1', 20, 100), ('2', 180, 100), ('C', 100, 100)])
        .put(&[('W', 62, 100), ('W', 138, 100), ('V', 20, 60), ('V', 20, 140), ('V', 180, 60), ('V', 180, 140)])
        .put(&[('K', 70, 130), ('K', 130, 130)])
        .map()
}

/// Let time pass with nothing happening in it.
fn skip_to(app: &mut App, tick: u64) {
    app.world_mut().resource_mut::<Tick>().0 = tick;
}

fn holder(app: &App, site: u64) -> u64 {
    get::<Owner>(app.world(), site).unwrap().0
}

fn cause(app: &App, player: u64) -> i32 {
    get::<Cause>(app.world(), player).unwrap().left
}

fn commander(app: &mut App, player: u64) -> Entity {
    let w = app.world_mut();
    let mut q = w.query::<(Entity, &Owner, &Commander)>();
    q.iter(w).find(|(_, o, _)| o.0 == player).unwrap().0
}

fn hash(app: &App) -> u64 {
    app.world().resource::<StateHash>().0
}

/// Blows the test wants struck, landing where the fighting would.
#[derive(Resource, Default)]
struct Blows {
    /// Company, men to kill, and whether it shatters.
    strike: Vec<(u64, usize, bool)>,
    raze: Vec<u64>,
    take: Vec<(u64, u64)>,
}

fn land(world: &mut World) {
    let blows = std::mem::take(&mut *world.resource_mut::<Blows>());
    for (company, men, shatters) in blows.strike {
        for (soldier, e) in commands::men_of(world, company).into_iter().rev().take(men) {
            let at = world.get::<Body>(e).unwrap().pos;
            despawn(world, soldier);
            world.resource_mut::<Chronicle>().0.push(Event::Fell { soldier, company, at });
        }
        if shatters {
            commands::men_of(world, company).into_iter().for_each(|(id, _)| despawn(world, id));
            despawn(world, company);
            world.resource_mut::<Chronicle>().0.push(Event::Shattered { company });
        }
    }
    for building in blows.raze {
        let owner = get::<Owner>(world, building).unwrap().0;
        despawn(world, building);
        world.resource_mut::<Chronicle>().0.push(Event::Razed { building, owner });
    }
    for (player, by) in blows.take {
        world.resource_mut::<Chronicle>().0.push(Event::CommanderDown { player, by });
    }
}

fn war(map: Arc<GameMap>, teams: &[u8]) -> App {
    let mut app = begin(map, teams);
    app.init_resource::<Blows>();
    app.edit_schedule(SimSchedule, |s| {
        s.add_systems(land.after(SimSet::Fight).before(SimSet::Work));
    });
    app
}

fn blow(app: &mut App, f: impl FnOnce(&mut Blows)) -> Vec<Event> {
    f(&mut app.world_mut().resource_mut::<Blows>());
    tick(app, 1)
}

fn keep(app: &mut App, player: u64) -> u64 {
    let w = app.world_mut();
    let mut q = w.query::<(&GameId, &Owner, &Building)>();
    q.iter(w).find(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep).unwrap().0.0
}

fn took(events: &[Event], place: u64) -> Option<u64> {
    events.iter().find_map(|e| match *e {
        Event::SiteTaken { site, by } if site == place => Some(by),
        _ => None,
    })
}

fn set_cause(app: &mut App, player: u64, left: i32) {
    get_mut::<Cause>(app.world_mut(), player).unwrap().left = left;
}

fn boon(app: &mut App, player: u64, moment: Moment, choice: Choice) {
    get_mut::<Council>(app.world_mut(), player).unwrap().made.push((moment, choice));
}

fn linked(app: &App, site: u64) -> bool {
    get::<Site>(app.world(), site).unwrap().linked
}

/// Give player 1 the City with a chain of wells behind it, at minute `m`.
fn crowned(m: u64) -> (App, u64) {
    let mut app = war(levant(), &[0, 1]);
    let (city, well) = (site(&mut app, SiteKind::City, 0), site(&mut app, SiteKind::Well, 0));
    host(&mut app, 1, CompanyKind::Sergeants, 5, 100, 100);
    secs(&mut app, 25);
    assert_eq!(holder(&app, city), 1);
    cede(&mut app, well, 1);
    skip_to(&mut app, m * MINUTE);
    tick(&mut app, 40);
    assert!(linked(&app, city));
    (app, city)
}

#[test]
fn a_site_falls_to_whoever_stands_there_alone_and_sooner_when_nobody_held_it() {
    let mut app = war(levant(), &[0, 1]);
    let village = site(&mut app, SiteKind::Village, 0);
    let ours = host(&mut app, 1, CompanyKind::Sergeants, 1, 26, 62)[0];
    assert_eq!(took(&secs(&mut app, 17), village), None);
    assert_eq!(took(&secs(&mut app, 5), village), Some(1));

    // Too far apart to come to blows, and both near enough to count.
    let theirs = host(&mut app, 2, CompanyKind::SpearGuard, 1, 14, 58)[0];
    let events = secs(&mut app, 40);
    assert_eq!(took(&events, village), None, "a village changed hands under its garrison");
    assert!(events.iter().any(|e| matches!(e, Event::SiteThreatened { by: 2, .. })));
    order(&mut app, 1, PlayerCommand::Disband { company: ours });
    assert_eq!(took(&secs(&mut app, 27), village), None);
    assert_eq!(took(&secs(&mut app, 6), village), Some(2));
    assert!(get::<Company>(app.world(), theirs).is_some());
}

#[test]
fn a_handful_left_behind_does_not_hold_up_an_army() {
    let mut app = war(levant(), &[0, 1]);
    let village = site(&mut app, SiteKind::Village, 0);
    cede(&mut app, village, 1);
    setup::raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 2, at(20, 62), 0);
    host(&mut app, 2, CompanyKind::Archers, 3, 20, 58);
    assert_eq!(took(&secs(&mut app, 32), village), Some(2));
    // Nor does it take anything by itself.
    let other = site(&mut app, SiteKind::Village, 2);
    setup::raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 2, at(20, 140), 0);
    assert_eq!(took(&secs(&mut app, 32), other), None);
}

#[test]
fn the_city_is_not_sneaked_and_opens_to_a_host() {
    let mut app = war(levant(), &[0, 1]);
    let city = site(&mut app, SiteKind::City, 0);
    let militia = |app: &mut App| {
        let w = app.world_mut();
        w.query_filtered::<&Owner, With<Company>>().iter(w).filter(|o| o.0 == 0).count()
    };
    assert_eq!(militia(&mut app), CITY_MILITIA);
    host(&mut app, 1, CompanyKind::Sergeants, 2, 100, 88);
    let sneaked = secs(&mut app, 60);
    assert_eq!(took(&sneaked, city), None);
    host(&mut app, 1, CompanyKind::Sergeants, 5, 100, 85);
    let opened = secs(&mut app, 22);
    assert_eq!(took(&opened, city), Some(1));
    assert_eq!(militia(&mut app), 0, "the militia fights on for an open City");
}

#[test]
fn townsmen_fight_whoever_comes_at_them_in_too_small_a_number() {
    let mut app = war(levant(), &[0, 1]);
    let few = host(&mut app, 1, CompanyKind::Levy, 1, 100, 90)[0];
    let intent = Intent::to(Task::Advance, at(100, 100));
    order(&mut app, 1, PlayerCommand::Order { companies: vec![few], intent, queued: false });
    let blood = secs(&mut app, 40);
    let fell = |ours: bool| blood.iter().filter(|e| matches!(e, Event::Fell { company, .. } if (*company == few) == ours)).count();
    assert!(fell(true) > 0 && fell(false) > 0, "{} of ours and {} of theirs fell", fell(true), fell(false));
}

#[test]
fn a_line_of_battle_sent_to_the_city_takes_it_as_it_stands() {
    let mut app = war(levant(), &[0, 1]);
    let city = site(&mut app, SiteKind::City, 0);
    let line = host(&mut app, 1, CompanyKind::Sergeants, 6, 80, 100);
    let intent = Intent::to(Task::March, at(100, 100));
    order(&mut app, 1, PlayerCommand::Order { companies: line, intent, queued: false });
    assert_eq!(took(&secs(&mut app, 50), city), Some(1));
}

#[test]
fn a_company_marches_on_without_the_man_shut_in_by_rock() {
    let map = Country::of('.', 200).put(&[('1', 20, 100), ('2', 100, 20)]).fill('#', 48..62, 40..60);
    let map = map.fill('.', 52..58, 44..56).map();
    let mut app = war(map, &[0, 1]);
    let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 55, 70)[0];
    let (_, last) = *commands::men_of(app.world(), id).last().unwrap();
    app.world_mut().get_mut::<Body>(last).unwrap().pos = at(55, 50);
    let intent = Intent::to(Task::March, at(175, 90));
    order(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    secs(&mut app, 100);
    assert!(dist(get::<Route>(app.world(), id).unwrap().anchor, at(175, 90)) < fx!("2"));
}

#[test]
fn a_long_order_over_mountains_is_carried_out_to_the_end() {
    // Spurs from either side by turns: at every one the straight line is wrong.
    let mut land = Country::of('.', 200).put(&[('1', 6, 190), ('2', 190, 6)]);
    for n in 0..8 {
        let (x, ys) = (20 + n * 20, if n % 2 == 0 { 0..185 } else { 15..200 });
        land = land.fill('#', x..x + 3, ys);
    }
    let mut app = war(land.map(), &[0, 1]);
    let id = host(&mut app, 1, CompanyKind::Turcopoles, 1, 10, 20)[0];
    let intent = Intent::to(Task::March, at(188, 188));
    order(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    let told = secs(&mut app, 2);
    assert!(!told.iter().any(|e| matches!(e, Event::NoWay { .. })), "they gave the way up");
    let route = get::<Route>(app.world(), id).unwrap();
    assert!(!route.short && dist(route.points.last().unwrap().at, at(188, 188)) < fx!("2"));
}

#[test]
fn a_company_walled_off_says_so() {
    let mut app = war(levant(), &[0, 1]);
    for y in 0..200 {
        build(&mut app, 2, BuildingKind::Wall, 45, y);
    }
    let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 30, 100)[0];
    let intent = Intent::to(Task::March, at(80, 100));
    order(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    let told = secs(&mut app, 10);
    let said = told.iter().filter(|e| matches!(e, Event::NoWay { company } if *company == id)).count();
    assert_eq!(said, 1, "one order, one word");
}

#[test]
fn a_commander_keeps_to_the_way_his_company_went() {
    let mut land = Country::of('.', 120).put(&[('1', 6, 110), ('2', 110, 6)]);
    land = land.fill('#', 40..43, 0..100).fill('#', 70..73, 20..120);
    let mut app = war(land.map(), &[0, 1]);
    let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 20, 60)[0];
    let him = commander(&mut app, 1);
    order(&mut app, 1, PlayerCommand::Ride { with: id, to: None });
    let intent = Intent::to(Task::March, at(100, 60));
    order(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    let mut behind = Fx::ZERO;
    for s in 0..160 {
        secs(&mut app, 1);
        let gap = dist(app.world().get::<Body>(him).unwrap().pos, get::<Route>(app.world(), id).unwrap().anchor);
        if s > 30 {
            behind = behind.max(gap);
        }
    }
    assert!(get::<Route>(app.world(), id).unwrap().arrived);
    assert!(behind < fx!("8"), "he fell {behind} tiles behind");
}

#[test]
fn land_pays_only_while_a_chain_joins_it_to_the_seat() {
    let map = Country::of('.', 220).put(&[('1', 10, 10), ('2', 210, 210), ('W', 70, 10), ('V', 130, 10)]).map();
    let mut app = war(map, &[0, 1]);
    let (well, village) = (site(&mut app, SiteKind::Well, 0), site(&mut app, SiteKind::Village, 0));
    cede(&mut app, well, 1);
    cede(&mut app, village, 1);
    secs(&mut app, 2);
    let (food, gold) = (stock(&app, 1, Good::Food), stock(&app, 1, Good::Gold));
    secs(&mut app, 60);
    assert_eq!((stock(&app, 1, Good::Food) - food, stock(&app, 1, Good::Gold) - gold), (60, 15));
    cede(&mut app, well, 2);
    secs(&mut app, 1);
    assert!(!linked(&app, village));
    let food = stock(&app, 1, Good::Food);
    secs(&mut app, 30);
    assert_eq!(stock(&app, 1, Good::Food), food, "land beyond the cut still pays");
    // A camp of his own closes the gap again.
    build(&mut app, 1, BuildingKind::Camp, 68, 20);
    secs(&mut app, 1);
    assert!(linked(&app, village));
}

#[test]
fn a_grant_gives_what_it_says_after_a_minute_of_unrest() {
    let mut app = war(levant(), &[0, 1]);
    let village = site(&mut app, SiteKind::Village, 1);
    cede(&mut app, village, 2);
    secs(&mut app, 2);
    get_mut::<Treasury>(app.world_mut(), 2).unwrap().0 = Goods([1000; 9]);
    let stable = build(&mut app, 2, BuildingKind::Stable, 170, 100);
    let cap = |app: &mut App| commands::strength_led(app.world_mut(), 2).1;
    let before = cap(&mut app);
    order(&mut app, 2, PlayerCommand::SetGrant { site: village, grant: Grant::Fief });
    secs(&mut app, 2);
    assert_eq!(cap(&mut app), before + Fx::ONE);
    order(&mut app, 2, PlayerCommand::Raise { at: stable, kind: CompanyKind::Mamluks, count: 1 });
    let gold = stock(&app, 2, Good::Gold);
    tick(&mut app, 1);
    let price = company_def(CompanyKind::Mamluks).price.get(Good::Gold);
    assert_eq!(gold - stock(&app, 2, Good::Gold), price * 3 / 4, "horse of a fief costs as much as any");
    // Back to demesne: nothing for a minute, unless a diwan keeps the books.
    order(&mut app, 2, PlayerCommand::SetGrant { site: village, grant: Grant::Demesne });
    secs(&mut app, 1);
    let food = stock(&app, 2, Good::Food);
    secs(&mut app, 50);
    assert_eq!(stock(&app, 2, Good::Food), food);
    boon(&mut app, 2, Moment::HolyCity, Choice::First);
    secs(&mut app, 5);
    assert!(stock(&app, 2, Good::Food) > food);
}

#[test]
fn an_endowment_mends_men_who_rest_there() {
    let mut app = war(levant(), &[0, 1]);
    let village = site(&mut app, SiteKind::Village, 0);
    cede(&mut app, village, 1);
    get_mut::<Site>(app.world_mut(), village).unwrap().grant = Grant::Endowment;
    let hurt = host(&mut app, 1, CompanyKind::Sergeants, 1, 20, 62)[0];
    let man = commands::men_of(app.world(), hurt)[0].1;
    app.world_mut().get_mut::<Health>(man).unwrap().hp = 10;
    skip_to(&mut app, MINUTE);
    secs(&mut app, 30);
    assert!(app.world().get::<Health>(man).unwrap().hp > 60);
}

fn caravans(app: &mut App) -> Vec<u64> {
    let w = app.world_mut();
    let mut ids: Vec<u64> = w.query_filtered::<&GameId, With<Caravan>>().iter(w).map(|id| id.0).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn a_caravan_walks_from_the_khan_to_the_market_and_pays_there() {
    let mut app = war(levant(), &[0, 1]);
    let khan = site(&mut app, SiteKind::Khan, 0);
    build(&mut app, 1, BuildingKind::Market, 26, 100);
    cede(&mut app, khan, 1);
    let mut paid = Vec::new();
    let mut sent = 0;
    for e in secs(&mut app, 240) {
        match e {
            Event::CaravanHome { owner: 1, gold } => paid.push(gold),
            Event::CaravanSent { owner: 1, .. } => sent += 1,
            _ => {}
        }
    }
    assert_eq!((paid, sent), (vec![60; 3], 3), "one leaves every 90 s and is about 30 s on the road");
    assert_eq!(stock(&app, 1, Good::Gold), setup::START_STOCK.get(Good::Gold) + 180);
}

#[test]
fn drivers_follow_a_road_that_goes_roughly_their_way() {
    // The road runs round by the north; straight across is shorter.
    let mut land = Country::of('.', 120).put(&[('1', 10, 60), ('2', 110, 110), ('K', 70, 60)]);
    land = land.fill('r', 12..73, 50..51).fill('r', 72..73, 50..60);
    let mut app = war(land.map(), &[0, 1]);
    let khan = site(&mut app, SiteKind::Khan, 0);
    cede(&mut app, khan, 1);
    secs(&mut app, 2);
    let c = caravans(&mut app)[0];
    let (mut on_road, mut all) = (0, 0);
    while let Some(b) = get::<Body>(app.world(), c).copied() {
        all += 1;
        on_road += u32::from(app.world().resource::<Map>().tile(Tile::under(b.pos)).road);
        secs(&mut app, 1);
        assert!(all < 120, "the caravan never came home");
    }
    assert!(on_road * 3 > all * 2, "{on_road} of {all} s on the road");
}

#[test]
fn a_raid_takes_most_of_a_caravan_and_guards_keep_it() {
    for guarded in [false, true] {
        let mut app = war(levant(), &[0, 1]);
        let khan = site(&mut app, SiteKind::Khan, 0);
        build(&mut app, 1, BuildingKind::Market, 26, 100);
        cede(&mut app, khan, 1);
        secs(&mut app, 5);
        let c = caravans(&mut app)[0];
        let p = get::<Body>(app.world(), c).unwrap().pos;
        let (x, y) = (p.x.to_num::<i32>(), p.y.to_num::<i32>());
        if guarded {
            host(&mut app, 1, CompanyKind::Sergeants, 1, x, y);
        }
        host(&mut app, 2, CompanyKind::Turkmens, 1, x - 2, y);
        let gold = stock(&app, 2, Good::Gold);
        let raids = secs(&mut app, 3).iter().filter(|e| matches!(e, Event::CaravanTaken { owner: 1, by: 2, .. })).count();
        assert_eq!(raids, usize::from(!guarded));
        assert_eq!(stock(&app, 2, Good::Gold) - gold, if guarded { 0 } else { 40 });
        assert_eq!(caravans(&mut app).len(), usize::from(guarded));
    }
}

#[test]
fn a_wall_across_the_road_sends_the_caravan_round() {
    let mut app = war(levant(), &[0, 1]);
    let khan = site(&mut app, SiteKind::Khan, 0);
    build(&mut app, 1, BuildingKind::Market, 26, 100);
    cede(&mut app, khan, 1);
    secs(&mut app, 2);
    for y in 90..130 {
        build(&mut app, 2, BuildingKind::Wall, 45, y);
    }
    let home = secs(&mut app, 80).iter().any(|e| matches!(e, Event::CaravanHome { .. }));
    assert!(home);
}

#[test]
fn the_city_drains_its_holders_rivals_and_half_as_fast_once_he_is_cut_off() {
    let (mut app, _) = crowned(9);
    let lost = |app: &mut App| {
        let before = (cause(app, 1), cause(app, 2));
        secs(app, 60);
        (before.0 - cause(app, 1), before.1 - cause(app, 2))
    };
    let (ours, theirs) = lost(&mut app);
    assert_eq!((ours, theirs), (0, 750), "a rival with fewer places loses 1.25 a second");
    let villages = [1, 3].map(|n| site(&mut app, SiteKind::Village, n));
    villages.iter().for_each(|&v| cede(&mut app, v, 2));
    secs(&mut app, 2);
    assert_eq!(lost(&mut app).1, 600);
    get_mut::<Site>(app.world_mut(), villages[0]).unwrap().grant = Grant::Endowment;
    assert_eq!(lost(&mut app).1, 510);
    // Cutting the chain is worth a raid, and does not make the City harmless.
    let well = site(&mut app, SiteKind::Well, 0);
    cede(&mut app, well, 2);
    skip_to(&mut app, 13 * MINUTE);
    secs(&mut app, 2);
    assert_eq!(lost(&mut app), (0, 240));
}

#[test]
fn a_finished_great_work_wears_down_every_enemy_until_it_falls() {
    let mut app = war(levant(), &[0, 1]);
    let work = |app: &mut App, level| {
        let k = keep(app, 1);
        let by = get::<Building>(app.world(), k).unwrap().at.step(9, 0);
        setup::raise_piece(app.world_mut(), 1, BuildingKind::GreatWork, by, 0, level)
    };
    let lost = |app: &mut App| {
        let before = (cause(app, 1), cause(app, 2));
        secs(app, 20);
        (before.0 - cause(app, 1), before.1 - cause(app, 2))
    };
    let walls = work(&mut app, 2);
    assert_eq!(lost(&mut app), (0, 0), "an unfinished one shames nobody");
    commands::raze(app.world_mut(), walls);
    let whole = work(&mut app, 3);
    assert_eq!(lost(&mut app), (0, 10 * DRAIN_GREAT));
    assert_eq!(get::<Cause>(app.world(), 2).unwrap().tolls[Toll::Great as usize], 10 * DRAIN_GREAT);
    commands::raze(app.world_mut(), whole);
    assert_eq!(lost(&mut app), (0, 0));
}

#[test]
fn the_city_costs_nobody_anything_before_its_hour() {
    let (mut app, _) = crowned(6);
    secs(&mut app, 60);
    assert_eq!(cause(&app, 2), CAUSE_START);
}

/// The way back for whoever is losing: go and stand before the holder's Keep.
#[test]
fn a_host_before_his_keep_stops_the_drain_and_bleeds_him() {
    let (mut app, _) = crowned(10);
    let keep = keep(&mut app, 1);
    let seat = get::<Building>(app.world(), keep).unwrap().centre();
    let host: Vec<u64> = (0..8)
        .map(|n| raise_company(app.world_mut(), 2, CompanyKind::Mamluks, 12, seat.add(V2::new(Fx::from_num(20), Fx::from_num(n * 3 - 9))), 0))
        .collect();
    let mut told = secs(&mut app, 1);
    let before = (cause(&app, 1), cause(&app, 2));
    told.extend(secs(&mut app, 20));
    assert!(cause(&app, 2) < before.1, "it counts before it has lasted");
    told.extend(secs(&mut app, 12));
    assert_eq!(told.iter().filter(|e| matches!(e, Event::Beset { player: 1, on: true })).count(), 1);
    let tolls = |app: &App, p: u64| get::<Cause>(app.world(), p).unwrap().tolls;
    let (ours, theirs) = (tolls(&app, 1), tolls(&app, 2));
    secs(&mut app, 20);
    let (now, them) = (tolls(&app, 1), tolls(&app, 2));
    assert_eq!(now[Toll::Siege as usize] - ours[Toll::Siege as usize], DRAIN_SIEGE * 10);
    assert_eq!(them[Toll::City as usize], theirs[Toll::City as usize], "the City still wears them down");
    for h in host {
        for (id, _) in commands::men_of(app.world_mut(), h) {
            despawn(app.world_mut(), id);
        }
        despawn(app.world_mut(), h);
    }
    let told = secs(&mut app, 4);
    assert!(told.iter().any(|e| matches!(e, Event::Beset { player: 1, on: false })));
    assert!(!get::<Cause>(app.world(), 1).unwrap().beset(app.world().resource::<Tick>().0));
}

#[test]
fn a_long_war_over_an_open_city_wears_twice_as_fast() {
    let mut app = war(levant(), &[0, 1]);
    let mut worn = |from: u64| {
        skip_to(&mut app, from);
        let before = cause(&app, 1);
        secs(&mut app, 20);
        before - cause(&app, 1)
    };
    let early = worn(CITY_FORSAKEN);
    assert!(early > 0);
    assert_eq!(worn(WEARY), early * 2);
}

#[test]
fn keeping_the_city_is_hailed_once_and_opens_a_council() {
    let (mut app, city) = crowned(1);
    let events = secs(&mut app, 181);
    assert_eq!(events.iter().filter(|e| matches!(e, Event::CityHailed { player: 1 })).count(), 1);
    assert_eq!(cause(&app, 1), CAUSE_START + HAIL_GAIN);
    assert_eq!(get::<Council>(app.world(), 1).unwrap().open, Some(Moment::HolyCity));
    order(&mut app, 1, PlayerCommand::Choose { choice: Choice::Second });
    secs(&mut app, 2);
    let council = get::<Council>(app.world(), 1).unwrap();
    assert!(council.open.is_none() && council.has(Faction::Crusader, Boon::TrueCross));
    get_mut::<Site>(app.world_mut(), city).unwrap().settled_at = 0;
    secs(&mut app, 5);
    assert_eq!(cause(&app, 1), CAUSE_START + HAIL_GAIN);
}

#[test]
fn losses_cost_cause_and_less_in_sight_of_home() {
    let mut app = war(levant(), &[0, 1]);
    let far = host(&mut app, 1, CompanyKind::Sergeants, 1, 90, 60)[0];
    let near = host(&mut app, 1, CompanyKind::Sergeants, 1, 24, 90)[0];
    blow(&mut app, |b| b.strike.push((far, 4, false)));
    assert_eq!(cause(&app, 1), CAUSE_START - 40);
    blow(&mut app, |b| b.strike.push((near, 4, false)));
    assert_eq!(cause(&app, 1), CAUSE_START - 60);
    blow(&mut app, |b| b.strike.push((far, 0, true)));
    assert_eq!(cause(&app, 1), CAUSE_START - 60 - TOLL_COMPANY, "nobody was charged for a company that was gone");
    blow(&mut app, |b| b.take.push((1, 2)));
    assert_eq!(cause(&app, 1), CAUSE_START - 60 - TOLL_COMPANY - TOLL_COMMANDER);
    boon(&mut app, 1, Moment::HolyCity, Choice::Second);
    let before = cause(&app, 1);
    blow(&mut app, |b| b.take.push((1, 2)));
    assert_eq!(before - cause(&app, 1), 2 * TOLL_COMMANDER);
    // A split, a merge or a disbanding is nobody's victory.
    let before = cause(&app, 1);
    order(&mut app, 1, PlayerCommand::Disband { company: near });
    secs(&mut app, 2);
    assert_eq!(cause(&app, 1), before);
    let tolls: i32 = get::<Cause>(app.world(), 1).unwrap().tolls.iter().sum();
    assert_eq!(tolls, CAUSE_START - before, "the ledger does not add up");
}

#[test]
fn a_realm_outlives_its_keep_while_it_has_somewhere_to_go() {
    let mut app = war(levant(), &[0, 1]);
    build(&mut app, 1, BuildingKind::Camp, 60, 60);
    let old = keep(&mut app, 1);
    let events = blow(&mut app, |b| b.raze.push(old));
    assert!(events.iter().any(|e| matches!(e, Event::SeatMoved { player: 1, .. })));
    secs(&mut app, 2);
    assert_eq!(cause(&app, 1), CAUSE_START - TOLL_KEEP);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    let camp = systems::Lay::read(app.world()).side(1).unwrap().seat.unwrap().id;
    blow(&mut app, |b| b.raze.push(camp));
    secs(&mut app, 1);
    let m = app.world().resource::<Match>();
    assert_eq!((m.phase, m.winner), (Phase::Over, Some(1)));
}

/// Stone by stone, through the same siege a player lays.
#[test]
fn engines_that_raze_the_last_keep_end_that_players_war() {
    for camp in [false, true] {
        let mut app = war(levant(), &[0, 1]);
        if camp {
            build(&mut app, 1, BuildingKind::Camp, 60, 40);
        }
        let old = keep(&mut app, 1);
        let engines = host(&mut app, 2, CompanyKind::Mangonel, 6, 31, 100);
        let intent = Intent { subject: old, ..Intent::to(Task::Attack, at(20, 100)) };
        order(&mut app, 2, PlayerCommand::Order { companies: engines, intent, queued: false });
        let mut told = Vec::new();
        for _ in 0..600 {
            told.extend(secs(&mut app, 1));
            if get::<Building>(app.world(), old).is_none_or(|b| !b.standing()) {
                break;
            }
        }
        assert!(told.iter().any(|e| matches!(e, Event::Razed { building, owner: 1 } if *building == old)), "the Keep still stands");
        told.extend(secs(&mut app, 1));
        assert_eq!(get::<Cause>(app.world(), 1).unwrap().tolls[Toll::Keep as usize], TOLL_KEEP);
        let fell = told.iter().any(|e| matches!(e, Event::RealmFell { player: 1 }));
        let m = app.world().resource::<Match>();
        assert_eq!((fell, m.phase, m.winner), if camp { (false, Phase::Running, None) } else { (true, Phase::Over, Some(1)) });
    }
}

#[test]
fn whoever_takes_a_keep_whole_is_praised_for_it_and_finds_its_stores() {
    let mut app = war(levant(), &[0, 1]);
    build(&mut app, 1, BuildingKind::Camp, 60, 40);
    let old = keep(&mut app, 1);
    let stock = |app: &App, p: u64| get::<Treasury>(app.world(), p).unwrap().0.get(Good::Iron);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.0[Good::Iron as usize] = 900;
    let men = host(&mut app, 2, CompanyKind::Sergeants, 2, 26, 100);
    let intent = Intent { subject: old, ..Intent::to(Task::Attack, at(20, 100)) };
    order(&mut app, 2, PlayerCommand::Order { companies: men, intent, queued: false });
    let had = stock(&app, 2);
    let mut told = Vec::new();
    for _ in 0..300 {
        told.extend(secs(&mut app, 1));
        if get::<Owner>(app.world(), old) == Some(&Owner(2)) {
            break;
        }
    }
    let praise = told.iter().filter(|e| matches!(e, Event::KeepHailed { player: 2, from: 1 })).count();
    assert_eq!(praise, 1, "the Keep was not taken, or it was not told once");
    let gained: i32 = CAUSE_START + HAIL_KEEP - get::<Cause>(app.world(), 2).unwrap().tolls.iter().sum::<i32>();
    assert_eq!(cause(&app, 2), gained);
    assert_eq!((stock(&app, 1), stock(&app, 2) - had), (600, 300));
}

#[test]
fn the_city_shelters_a_king_without_a_keep() {
    let (mut app, city) = crowned(2);
    let old = keep(&mut app, 1);
    blow(&mut app, |b| b.raze.push(old));
    secs(&mut app, 2);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    assert_eq!(systems::Lay::read(app.world()).side(1).unwrap().seat.unwrap().id, city);
}

#[test]
fn an_idle_match_ends_and_when_all_fall_together_the_last_lord_of_the_city_wins() {
    let mut app = war(levant(), &[0, 1]);
    skip_to(&mut app, 5 * MINUTE);
    get_mut::<Cause>(app.world_mut(), 2).unwrap().city_at = 5000;
    let mut guard = 0;
    while app.world().resource::<Match>().phase == Phase::Running {
        step(app.world_mut());
        guard += 1;
        assert!(guard < 80 * MINUTE, "nobody ever loses");
    }
    let m = app.world().resource::<Match>();
    assert_eq!(m.winner, Some(1));
    assert!(m.ended_at > 40 * MINUTE && m.ended_at < 80 * MINUTE, "ended at {} s", m.ended_at / 20);
}

#[test]
fn a_fallen_host_goes_home_and_its_places_are_open_to_all() {
    let map = Country::of('.', 160).put(&[('1', 20, 20), ('2', 140, 20), ('3', 80, 140), ('V', 30, 60)]).map();
    let mut app = war(map, &[0, 1, 2]);
    let village = site(&mut app, SiteKind::Village, 0);
    cede(&mut app, village, 1);
    secs(&mut app, 2);
    set_cause(&mut app, 1, 0);
    secs(&mut app, 1);
    let w = app.world_mut();
    let men = w.query::<(&Owner, &Soldier)>().iter(w).filter(|(o, _)| o.0 == 1).count();
    assert_eq!(men, 0);
    assert_eq!(holder(&app, village), 0);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    order(&mut app, 2, PlayerCommand::Capitulate);
    tick(&mut app, 1);
    let places: Vec<(u64, u8)> = systems::standings(app.world()).iter().map(|s| (s.player, s.place)).collect();
    assert_eq!(places, [(3, 1), (2, 2), (1, 3)]);
    assert_eq!(app.world().resource::<Match>().winner, Some(2));
}

#[test]
fn a_team_stands_while_one_of_it_does_and_shares_the_place() {
    let map = Country::of('.', 160).put(&[('1', 20, 20), ('2', 140, 20), ('3', 20, 140), ('4', 140, 140)]).map();
    let mut app = war(map, &[0, 1, 0, 1]);
    order(&mut app, 1, PlayerCommand::Capitulate);
    secs(&mut app, 2);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    order(&mut app, 3, PlayerCommand::Capitulate);
    tick(&mut app, 1);
    let places: Vec<(u64, u8)> = systems::standings(app.world()).iter().map(|s| (s.player, s.place)).collect();
    assert_eq!(places, [(2, 1), (4, 1), (1, 2), (3, 2)]);
}

#[test]
fn help_is_offered_at_each_line_and_chosen_for_the_silent() {
    let mut app = war(levant(), &[0, 1]);
    set_cause(&mut app, 1, 7_499);
    secs(&mut app, 2);
    let first = get::<Cause>(app.world(), 1).unwrap().offer.unwrap();
    order(&mut app, 1, PlayerCommand::Answer { call: first.calls[2] });
    secs(&mut app, 60);
    let c = get::<Cause>(app.world(), 1).unwrap().clone();
    assert_eq!((c.taken[0].0, c.taken.len(), c.offer), (first.calls[2], 1, None), "one line, one offer");
    set_cause(&mut app, 1, 4_000);
    secs(&mut app, 2);
    let second = get::<Cause>(app.world(), 1).unwrap().offer.unwrap();
    assert!(!second.calls.contains(&first.calls[2]));
    secs(&mut app, 46);
    assert_eq!(get::<Cause>(app.world(), 1).unwrap().taken[1].0, second.calls[0]);
    assert!(get::<Cause>(app.world(), 2).unwrap().taken.is_empty());
}

fn answer(app: &mut App, player: u64, call: Call) {
    get_mut::<Cause>(app.world_mut(), player).unwrap().answered = Some(call);
}

fn led(app: &mut App, player: u64, kind: CompanyKind) -> usize {
    let w = app.world_mut();
    w.query::<(&Owner, &Company)>().iter(w).filter(|(o, c)| o.0 == player && c.kind == kind).count()
}

#[test]
fn every_crusader_call_does_what_it_promises() {
    let mut app = war(levant(), &[0, 1]);
    secs(&mut app, 2);
    answer(&mut app, 1, Call::Fleet);
    secs(&mut app, 58);
    assert_eq!(led(&mut app, 1, CompanyKind::Knights), 0);
    secs(&mut app, 5);
    assert_eq!((led(&mut app, 1, CompanyKind::Knights), led(&mut app, 1, CompanyKind::Crossbows)), (1, 1));

    let gold = stock(&app, 1, Good::Gold);
    answer(&mut app, 1, Call::Loan);
    secs(&mut app, 1);
    assert!(stock(&app, 1, Good::Gold) >= gold + 298);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add(Good::Gold, 500);
    secs(&mut app, 240);
    assert_eq!(stock(&app, 1, Good::Gold), gold + 500 + 300 - 390);

    let camp = build(&mut app, 1, BuildingKind::Camp, 60, 60);
    get_mut::<Health>(app.world_mut(), camp).unwrap().hp = 100;
    answer(&mut app, 1, Call::Masons);
    secs(&mut app, 1);
    let mended = *get::<Health>(app.world(), camp).unwrap();
    assert_eq!((mended.hp, mended.max), (910, 910));
    secs(&mut app, 302);
    let after = *get::<Health>(app.world(), camp).unwrap();
    assert_eq!((after.hp, after.max), (700, 700));

    let company = host(&mut app, 1, CompanyKind::Sergeants, 1, 30, 100)[0];
    *get_mut::<Nerve>(app.world_mut(), company).unwrap() = Nerve { now: fx!("5"), broken: true, ..Nerve::default() };
    answer(&mut app, 1, Call::Vow);
    secs(&mut app, 1);
    let n = *get::<Nerve>(app.world(), company).unwrap();
    assert!(!n.broken && n.now == nerve::NERVE_MAX);

    let settlers = |app: &mut App| {
        let w = app.world_mut();
        w.query::<(&Owner, &Settler)>().iter(w).filter(|(o, _)| o.0 == 1).count()
    };
    let before = settlers(&mut app);
    answer(&mut app, 1, Call::Pilgrims);
    secs(&mut app, 1);
    assert_eq!(settlers(&mut app), before + 10);
}

#[test]
fn every_ayyubid_call_does_what_it_promises() {
    let mut app = war(levant(), &[0, 1]);
    secs(&mut app, 2);
    let (before, _) = commands::strength_led(app.world_mut(), 2);
    answer(&mut app, 2, Call::Emirs);
    secs(&mut app, 1);
    assert_eq!(led(&mut app, 2, CompanyKind::Turkmens), 3);
    assert_eq!(commands::strength_led(app.world_mut(), 2).0, before, "men on loan crowd out a realm's own");
    // They go home on the day, however they have been split since.
    let guest = {
        let w = app.world_mut();
        w.query::<(&GameId, &Company)>().iter(w).find(|(_, c)| c.kind == CompanyKind::Turkmens).unwrap().0.0
    };
    order(&mut app, 2, PlayerCommand::Split { company: guest, men: 4 });
    secs(&mut app, 297);
    assert_eq!(led(&mut app, 2, CompanyKind::Turkmens), 4);
    secs(&mut app, 4);
    assert_eq!(led(&mut app, 2, CompanyKind::Turkmens), 0);

    get_mut::<Treasury>(app.world_mut(), 2).unwrap().0 = Goods([5000; 9]);
    let hall = build(&mut app, 2, BuildingKind::Barracks, 172, 100);
    answer(&mut app, 2, Call::Alms);
    secs(&mut app, 1);
    order(&mut app, 2, PlayerCommand::Raise { at: hall, kind: CompanyKind::SpearGuard, count: 5 });
    tick(&mut app, 1);
    let queued = get::<Yard>(app.world(), hall).unwrap().queue.len();
    assert_eq!(5000 - stock(&app, 2, Good::Gold), (queued as i32 - 4).max(0) * company_def(CompanyKind::SpearGuard).price.get(Good::Gold));

    let him = commander(&mut app, 1);
    let far = at(100, 160);
    app.world_mut().get_mut::<Body>(him).unwrap().pos = far;
    assert!(!app.world().resource::<Vision>().sees(1, far));
    answer(&mut app, 2, Call::Guides);
    secs(&mut app, 2);
    assert!(app.world().resource::<Vision>().sees(1, far));
    secs(&mut app, 181);
    assert!(!app.world().resource::<Vision>().sees(1, far));
}

#[test]
fn the_fidais_take_a_lone_commander_and_not_a_guarded_one() {
    for guards in [0, 2] {
        let mut app = war(levant(), &[0, 1]);
        let him = commander(&mut app, 1);
        app.world_mut().get_mut::<Body>(him).unwrap().pos = at(60, 40);
        host(&mut app, 1, CompanyKind::Sergeants, guards, 60, 42);
        answer(&mut app, 2, Call::Fidais);
        let warned = secs(&mut app, 2);
        assert!(warned.iter().any(|e| matches!(e, Event::CommanderMarked { player: 1, by: 2 })));
        secs(&mut app, 62);
        let fate = app.world().get::<Commander>(him).unwrap().fate;
        assert_eq!(fate == Fate::Free, guards == 2);
        assert_eq!(cause(&app, 1), CAUSE_START - if guards == 2 { 0 } else { TOLL_COMMANDER });
        secs(&mut app, 185);
        assert_eq!(app.world().get::<Commander>(him).unwrap().fate, Fate::Free, "he never came home");
    }
}

#[test]
fn a_council_opens_with_the_keep_and_its_choice_changes_what_can_be_raised() {
    let mut app = war(levant(), &[0, 1]);
    let k = keep(&mut app, 2);
    get_mut::<Building>(app.world_mut(), k).unwrap().level = 2;
    get_mut::<Treasury>(app.world_mut(), 2).unwrap().0 = Goods([1000; 9]);
    let raise = PlayerCommand::Raise { at: k, kind: CompanyKind::Mamluks, count: 1 };
    order(&mut app, 2, raise.clone());
    secs(&mut app, 1);
    assert!(get::<Yard>(app.world(), k).unwrap().queue.is_empty());
    order(&mut app, 2, PlayerCommand::Choose { choice: Choice::First });
    order(&mut app, 2, raise);
    tick(&mut app, 1);
    let queue = &get::<Yard>(app.world(), k).unwrap().queue;
    assert_eq!((queue.len(), queue[0].done), (1, fx!("20")));
    assert_eq!(get::<Council>(app.world(), 2).unwrap().made, [(Moment::KeepTwo, Choice::First)]);
}

#[test]
fn concentric_walls_stand_longer() {
    let mut app = war(levant(), &[0, 1]);
    let tower = build(&mut app, 1, BuildingKind::Tower, 30, 100);
    let house = build(&mut app, 1, BuildingKind::House, 34, 100);
    boon(&mut app, 1, Moment::KeepThree, Choice::First);
    secs(&mut app, 1);
    assert_eq!(get::<Health>(app.world(), tower).unwrap().max, 1800);
    assert_eq!(get::<Health>(app.world(), house).unwrap().max, 500);
}

/// Three players, everything the campaign does, two machines, one of which is
/// saved and loaded on the way.
#[test]
fn two_machines_agree_through_a_whole_campaign() {
    let map = Country::of('d', 200)
        .put(&[('1', 20, 100), ('2', 180, 100), ('3', 100, 180), ('C', 100, 100)])
        .put(&[('W', 60, 100), ('W', 140, 100), ('W', 100, 140), ('V', 20, 60), ('V', 180, 60), ('V', 140, 180)])
        .put(&[('K', 60, 130), ('K', 130, 130), ('K', 100, 60)])
        .map();
    let mut apps = [war(map.clone(), &[0, 1, 2]), war(map.clone(), &[0, 1, 2])];
    let mut kinds = std::collections::BTreeSet::new();
    for t in 0..20 * 420u64 {
        for app in &mut apps {
            match t {
                40 => {
                    host(app, 1, CompanyKind::Sergeants, 5, 98, 100);
                    host(app, 2, CompanyKind::Turkmens, 2, 180, 62);
                    host(app, 3, CompanyKind::Crossbows, 1, 100, 140);
                    host(app, 2, CompanyKind::Archers, 1, 140, 100);
                    for (n, p) in [(0, 1), (1, 2)] {
                        let s = site(app, SiteKind::Khan, n);
                        cede(app, s, p);
                        let w = site(app, SiteKind::Well, n);
                        cede(app, w, p);
                    }
                    skip_to(app, 9 * MINUTE);
                }
                1000 => {
                    set_cause(app, 2, 4_900);
                    set_cause(app, 3, 2_000);
                    answer(app, 2, Call::Emirs);
                    answer(app, 1, Call::Masons);
                }
                600 => {
                    let w = app.world_mut();
                    let mut q = w.query::<(&GameId, &Owner, &Company)>();
                    let mut ids: Vec<u64> = q.iter(w).filter(|(_, o, _)| o.0 == 2).map(|(id, ..)| id.0).collect();
                    ids.sort_unstable();
                    ids.truncate(3);
                    let intent = Intent::to(Task::March, at(60, 80));
                    order(app, 2, PlayerCommand::Order { companies: ids, intent, queued: false });
                }
                4000 => {
                    let k = keep(app, 3);
                    app.world_mut().resource_mut::<Blows>().raze.push(k);
                }
                _ => {}
            }
        }
        if t == 3001 {
            let bytes = save(apps[0].world_mut());
            Loaded::read(&bytes).unwrap().restore(apps[1].world_mut(), map.clone()).unwrap();
        }
        for app in &mut apps {
            step(app.world_mut());
            for e in &app.world().resource::<Chronicle>().0 {
                kinds.insert(format!("{e:?}").split(' ').next().unwrap().to_owned());
            }
        }
        assert_eq!(hash(&apps[0]), hash(&apps[1]), "parted at tick {t}");
    }
    for k in ["SiteTaken", "CaravanSent", "CaravanTaken", "CallTaken", "CityHailed", "RealmFell"] {
        assert!(kinds.contains(k), "{k} never happened: {kinds:?}");
    }
    assert!(cause(&apps[0], 2) < 4_900);
}

/// Two islands: a seat and a well on one, a village on the other.
fn strait() -> Arc<GameMap> {
    Country::of('.', 200)
        .fill('~', 90..128, 0..200)
        .put(&[('1', 40, 100), ('2', 180, 20), ('W', 70, 60), ('V', 175, 150)])
        .map()
}

#[test]
fn a_harbour_joins_a_village_across_the_water_to_the_seat() {
    let mut app = war(strait(), &[0, 1]);
    let village = site(&mut app, SiteKind::Village, 0);
    cede(&mut app, village, 1);
    secs(&mut app, 2);
    assert!(!linked(&app, village), "nothing crosses the strait");
    let harbour = build(&mut app, 1, BuildingKind::Harbour, 87, 100);
    secs(&mut app, 2);
    assert!(linked(&app, village));
    let before = stock(&app, 1, Good::Food);
    secs(&mut app, 10);
    assert!(stock(&app, 1, Good::Food) > before, "it pays nothing");
    blow(&mut app, |b| b.raze.push(harbour));
    secs(&mut app, 2);
    assert!(!linked(&app, village));
}

#[test]
fn a_captive_comes_home_to_his_seat_for_a_ransom_or_later_for_nothing() {
    for gold in [150, 149] {
        let mut app = war(levant(), &[0, 1]);
        let him = commander(&mut app, 1);
        // A camp of his own beside the place he is taken at, which is not his seat.
        build(&mut app, 1, BuildingKind::Camp, 90, 40);
        app.world_mut().get_mut::<Body>(him).unwrap().pos = at(88, 44);
        get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Gold, gold)]);
        let id = app.world().get::<GameId>(him).unwrap().0;
        app.world_mut().resource_mut::<systems::Wounds>().0.push(systems::Wound { to: id, by: 0, hurt: 100_000 });
        secs(&mut app, 88);
        assert_ne!(app.world().get::<Commander>(him).unwrap().fate, Fate::Free);
        let told = secs(&mut app, 5);
        let bought = told.iter().any(|e| matches!(e, Event::CommanderHome { player: 1, ransom: 150 }));
        assert_eq!((bought, stock(&app, 1, Good::Gold)), if gold == 150 { (true, 0) } else { (false, 149) });
        if !bought {
            let told = secs(&mut app, 92);
            assert!(told.iter().any(|e| matches!(e, Event::CommanderHome { player: 1, ransom: 0 })));
        }
        assert!(dist(app.world().get::<Body>(him).unwrap().pos, at(20, 100)) < fx!("10"), "he is not at his seat");
        assert_eq!(cause(&app, 1), CAUSE_START - TOLL_COMMANDER);
    }
}

fn nerve(app: &App, company: u64) -> Fx {
    get::<Nerve>(app.world(), company).unwrap().now
}

#[test]
fn the_true_cross_carries_further_than_any_banner() {
    let mut mended = Vec::new();
    for relic in [false, true] {
        let mut app = war(levant(), &[0, 1]);
        if relic {
            boon(&mut app, 1, Moment::HolyCity, Choice::Second);
        }
        let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 60, 40)[0];
        let him = commander(&mut app, 1);
        app.world_mut().get_mut::<Body>(him).unwrap().pos = at(78, 40);
        get_mut::<Nerve>(app.world_mut(), id).unwrap().now = fx!("40");
        secs(&mut app, 5);
        mended.push(nerve(&app, id) - fx!("40"));
    }
    assert!(mended[1] > mended[0] * 3 / 2, "{mended:?}");
}

#[test]
fn a_sworn_order_stands_longer_and_the_vow_stops_a_panic() {
    let mut left = Vec::new();
    for sworn in [false, true] {
        let mut app = war(levant(), &[0, 1]);
        if sworn {
            boon(&mut app, 1, Moment::KeepTwo, Choice::First);
        }
        let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 60, 40)[0];
        for (man, _) in commands::men_of(app.world(), id).into_iter().take(3) {
            app.world_mut().resource_mut::<systems::Wounds>().0.push(systems::Wound { to: man, by: 0, hurt: 100_000 });
        }
        tick(&mut app, 4);
        left.push(nerve(&app, id));
    }
    assert!(left[1] > left[0] + fx!("5"), "{left:?}");

    for vow in [false, true] {
        let mut app = war(levant(), &[0, 1]);
        if vow {
            answer(&mut app, 1, Call::Vow);
            secs(&mut app, 2);
        }
        let near = host(&mut app, 1, CompanyKind::Sergeants, 1, 60, 40)[0];
        let runs = host(&mut app, 1, CompanyKind::Levy, 1, 60, 48)[0];
        get_mut::<Nerve>(app.world_mut(), runs).unwrap().now = Fx::ONE;
        tick(&mut app, 4);
        assert_eq!(nerve(&app, near) == fx!("100"), vow);
    }
}

#[test]
fn preached_levies_go_home_whole_when_they_shatter() {
    for (preached, home) in [(false, 8), (true, 16)] {
        let mut app = war(levant(), &[0, 1]);
        if preached {
            boon(&mut app, 2, Moment::HolyCity, Choice::Second);
        }
        let id = host(&mut app, 2, CompanyKind::Levy, 1, 140, 60)[0];
        let now = now(&app);
        let mut n = get_mut::<Nerve>(app.world_mut(), id).unwrap();
        (n.now, n.breaks, n.broke_at) = (Fx::ONE, 1, now);
        let told = tick(&mut app, 4);
        assert!(told.iter().any(|e| matches!(e, Event::Shattered { company } if *company == id)));
        let w = app.world_mut();
        assert_eq!(w.query::<&Settler>().iter(w).count(), home);
    }
}

#[test]
fn great_engines_and_fire_masters_reach_men_who_think_themselves_safe() {
    let cases = [(1, CompanyKind::Mangonel, Moment::KeepThree, 16), (2, CompanyKind::Naffatun, Moment::KeepThree, 6)];
    for (player, kind, moment, gap) in cases {
        for master in [false, true] {
            let mut app = war(levant(), &[0, 1]);
            if master {
                boon(&mut app, player, moment, Choice::Second);
            }
            let by = host(&mut app, player, kind, 1, 60, 40)[0];
            let foe = host(&mut app, 3 - player, CompanyKind::Levy, 1, 60 + gap, 40)[0];
            // Both keep their ground, so only the length of the throw tells.
            for (id, p) in [(by, player), (foe, 3 - player)] {
                let stay = Intent::to(Task::Hold, get::<Route>(app.world(), id).unwrap().anchor);
                order(&mut app, p, PlayerCommand::Order { companies: vec![id], intent: stay, queued: false });
            }
            let shot = secs(&mut app, 3).iter().any(|e| matches!(e, Event::Shot { by: b, .. } if *b == by));
            assert_eq!(shot, master, "{kind:?}");
        }
    }
}

#[test]
fn a_city_given_up_on_terms_has_to_be_kept_like_any_other() {
    let mut app = war(levant(), &[0, 1]);
    let city = site(&mut app, SiteKind::City, 0);
    cede(&mut app, city, 1);
    get_mut::<Site>(app.world_mut(), city).unwrap().grant = Grant::Fief;
    host(&mut app, 1, CompanyKind::Sergeants, 2, 100, 100);
    // A ring has to weigh twice what it shuts in.
    for (dx, dy) in [(12, 0), (-12, 0), (0, 12), (0, -12), (8, 8), (-8, -8), (8, -8)] {
        host(&mut app, 2, CompanyKind::SpearGuard, 1, 100 + dx, 100 + dy);
    }
    secs(&mut app, 3);
    let e = entity(app.world(), city).unwrap();
    app.world_mut().get_mut::<Siege>(e).expect("a ring shuts it in").terms = Terms::Accepted;
    let told = secs(&mut app, 2);
    assert_eq!(took(&told, city), Some(2));
    let s = *get::<Site>(app.world(), city).unwrap();
    assert!(s.grant == Grant::Demesne && s.settled_at > now(&app) + 2 * MINUTE);
}

#[test]
fn a_well_in_green_country_watches_the_crossing() {
    let mut app = war(levant(), &[0, 1]);
    let well = site(&mut app, SiteKind::Well, 0);
    secs(&mut app, 1);
    let far = at(62, 118);
    assert!(!app.world().resource::<Vision>().sees(0, far));
    cede(&mut app, well, 1);
    secs(&mut app, 1);
    assert!(app.world().resource::<Vision>().sees(0, far));
}

#[test]
fn men_called_off_give_back_no_more_than_was_paid() {
    let mut app = war(levant(), &[0, 1]);
    get_mut::<Treasury>(app.world_mut(), 2).unwrap().0 = Goods([1000; 9]);
    answer(&mut app, 2, Call::Alms);
    secs(&mut app, 2);
    for _ in 0..20 {
        setup::spawn_settler(app.world_mut(), 2, at(180, 106));
    }
    let hall = build(&mut app, 2, BuildingKind::Barracks, 170, 108);
    order(&mut app, 2, PlayerCommand::Raise { at: hall, kind: CompanyKind::SpearGuard, count: 1 });
    let mut out = 0;
    for _ in 0..90 {
        secs(&mut app, 1);
        out = get::<Yard>(app.world(), hall).unwrap().queue.first().map_or(out, |m| m.out);
        if out >= 2 {
            break;
        }
    }
    assert!(out >= 2, "nobody came to the hall");
    assert_eq!(get::<Yard>(app.world(), hall).unwrap().queue[0].paid.get(Good::Gold), 0);
}
