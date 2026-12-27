//! How an army answers the hand that leads it.

use crate::common::*;
use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::battle_line::{pitch, slot_at};
use saladin_sim::*;

fn bodies(app: &App, company: u64) -> Vec<Body> {
    commands::men_of(app.world(), company).iter().map(|m| *app.world().get::<Body>(m.1).unwrap()).collect()
}

/// The furthest any man is from his place in a halted line.
fn disorder(app: &App, company: u64) -> Fx {
    let (route, order) = (part::<Route>(app, company), part::<Orders>(app, company).now);
    let kind = part::<Company>(app, company).kind;
    let at: Vec<V2> = men(app, company).iter().map(|m| m.1).collect();
    let n = at.len() as i32;
    let place = |i: usize| slot_at(route.anchor, route.heading, order.shape, i as i32, n, route.files, pitch(kind));
    at.iter().enumerate().map(|(i, p)| dist(*p, place(i))).max().unwrap()
}

#[test]
fn every_man_steps_off_on_the_tick_of_the_order() {
    let mut app = meadow(70);
    let kinds = [CompanyKind::Sergeants, CompanyKind::Knights, CompanyKind::Crossbows, CompanyKind::Levy];
    let ids: Vec<u64> = kinds.iter().enumerate().map(|(n, &k)| raise(&mut app, 1, k, (30, 14 + 12 * n as i32), 0)).collect();
    for goal in [(60, 30), (8, 30), (30, 60), (12, 10), (50, 55)] {
        tick(&mut app, 30);
        let before: Vec<Vec<Body>> = ids.iter().map(|&i| bodies(&app, i)).collect();
        send(&mut app, 1, &ids, Task::March, goal);
        tick(&mut app, 1);
        for (id, was) in ids.iter().zip(&before) {
            let still = bodies(&app, *id).iter().zip(was).filter(|(a, b)| a.pos == b.pos).count();
            assert_eq!(still, 0, "{still} men of {id} stood still when sent to {goal:?}");
        }
    }
}

#[test]
fn a_hundred_companies_ordered_at_once_all_set_off_at_once() {
    let mut app = meadow(120);
    let ids: Vec<u64> = (0..100).map(|n| raise(&mut app, 1, CompanyKind::Sergeants, (8 + n % 10 * 8, 8 + n / 10 * 5), 0)).collect();
    for y in (0..100).filter(|y| y % 25 != 0) {
        build(&mut app, 1, BuildingKind::Palisade, (95, y), 0);
    }
    let before: Vec<V2> = ids.iter().map(|&i| men(&app, i)[0].1).collect();
    for &id in &ids {
        send(&mut app, 1, &[id], Task::March, (110, 60));
    }
    tick(&mut app, 1);
    let still = ids.iter().zip(&before).filter(|(id, was)| men(&app, **id)[0].1 == **was).count();
    assert_eq!(still, 0, "companies waited for a way to be found");
}

#[test]
fn a_halted_company_stands_in_its_ranks_within_two_seconds() {
    let mut app = meadow(70);
    for (n, kind) in [CompanyKind::Sergeants, CompanyKind::Knights, CompanyKind::Levy].into_iter().enumerate() {
        let id = raise(&mut app, 1, kind, (12, 14 + 16 * n as i32), 0);
        let at = Tile::new(45, 14 + 16 * n as i32).centre();
        for (shape, facing) in [(Shape::Line, 4), (Shape::Wedge, 8), (Shape::Square, 0), (Shape::Column, 12)] {
            let at = if facing == 8 { at.sub(V2::new(Fx::from_num(20), Fx::ZERO)) } else { at };
            let intent = Intent { shape, facing: Some(facing), ..Intent::to(Task::March, at) };
            give(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
            tick(&mut app, 1);
            let mut waited = 0;
            while !part::<Route>(&app, id).arrived {
                tick(&mut app, 1);
                waited += 1;
                assert!(waited < 700, "{kind:?} never arrived");
            }
            tick(&mut app, 40);
            assert_eq!(part::<Route>(&app, id).heading, facing);
            assert!(disorder(&app, id) < fx!("0.3"), "{kind:?} in {shape:?} is {} out", disorder(&app, id));
        }
    }
}

#[test]
fn ranks_hold_together_on_the_way() {
    let mut app = meadow(70);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (10, 20), 0);
    send(&mut app, 1, &[id], Task::March, (60, 45));
    tick(&mut app, 40);
    let mut lines = 0;
    while !part::<Route>(&app, id).arrived {
        tick(&mut app, 1);
        let at = men(&app, id);
        let widest = at.iter().flat_map(|a| at.iter().map(move |b| dist(a.1, b.1))).max().unwrap();
        assert!(widest < fx!("6"), "the company is strung out over {widest} tiles");
        lines += 1;
    }
    assert!(lines > 200);
}

/// A wall across the meadow with a gate in it.
fn walled() -> App {
    let mut app = meadow(70);
    let gate = placement::astride(BuildingKind::Gatehouse, Tile::new(35, 30), 1);
    build(&mut app, 1, BuildingKind::Gatehouse, (gate.tx, gate.ty), 1);
    for y in 0..70 {
        if app.world().resource::<Works>().cell(Tile::new(35, y)).is_none() {
            build(&mut app, 1, BuildingKind::Wall, (35, y), 0);
        }
    }
    app
}

#[test]
fn companies_meeting_in_a_gate_flow_through_it() {
    let mut app = walled();
    let west: Vec<u64> = (0..2).map(|n| raise(&mut app, 1, CompanyKind::Sergeants, (22, 24 + 12 * n), 0)).collect();
    let east: Vec<u64> = (0..2).map(|n| raise(&mut app, 1, CompanyKind::Sergeants, (48, 24 + 12 * n), 8)).collect();
    send(&mut app, 1, &west, Task::March, (52, 30));
    send(&mut app, 1, &east, Task::March, (18, 30));
    // Nobody may spend two seconds within a third of a tile while his company marches.
    let mut past: Vec<Vec<(u64, V2)>> = Vec::new();
    for _ in 0..500 {
        tick(&mut app, 1);
        let now: Vec<(u64, V2)> = west
            .iter()
            .chain(&east)
            .filter(|&&id| !part::<Route>(&app, id).arrived)
            .flat_map(|&id| men(&app, id))
            .collect();
        if let Some(then) = past.len().checked_sub(40).map(|n| &past[n]) {
            for (id, at) in &now {
                let stood = then.iter().any(|(i, p)| i == id && dist(*p, *at) < fx!("0.3"));
                assert!(!stood, "{id} is stuck at {at:?}");
            }
        }
        past.push(now);
    }
    let wall = Fx::from_num(35);
    assert!(west.iter().all(|&id| men(&app, id).iter().all(|m| m.1.x > wall)), "someone stayed west");
    assert!(east.iter().all(|&id| men(&app, id).iter().all(|m| m.1.x < wall)), "someone stayed east");
}

#[test]
fn a_shut_enemy_wall_is_walked_round() {
    let mut app = meadow(60);
    for y in 10..60 {
        build(&mut app, 2, BuildingKind::Wall, (30, y), 0);
    }
    let id = raise(&mut app, 1, CompanyKind::Knights, (20, 40), 0);
    send(&mut app, 1, &[id], Task::March, (40, 40));
    tick(&mut app, 600);
    assert!(men(&app, id).iter().all(|m| m.1.x > Fx::from_num(31)), "{:?}", men(&app, id));
}

#[test]
fn a_mixed_group_arrives_together_with_its_bowmen_behind() {
    let mut app = meadow(90);
    let bows = raise(&mut app, 1, CompanyKind::Crossbows, (24, 40), 0);
    let foot = raise(&mut app, 1, CompanyKind::Sergeants, (14, 30), 0);
    let horse = raise(&mut app, 1, CompanyKind::Knights, (16, 50), 0);
    let ids = [bows, foot, horse];
    let intent = Intent { facing: Some(0), ..Intent::to(Task::March, Tile::new(65, 40).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: ids.to_vec(), intent, queued: false });
    let mut at = [0; 3];
    for t in 1..900 {
        tick(&mut app, 1);
        for (n, &id) in ids.iter().enumerate() {
            if at[n] == 0 && part::<Route>(&app, id).arrived {
                at[n] = t;
            }
        }
    }
    let (first, last) = (at.iter().min().unwrap(), at.iter().max().unwrap());
    assert!(*first > 0 && last - first < 80, "arrived at {at:?}");
    let x = |id| part::<Route>(&app, id).anchor.x;
    assert!(x(bows) < x(foot) - Fx::ONE, "the crossbows stand in front of the foot");
}

#[test]
fn a_march_passes_an_enemy_and_an_advance_stops_to_fight_him() {
    for (task, fights) in [(Task::March, false), (Task::Advance, true)] {
        let mut app = meadow(80);
        let id = raise(&mut app, 1, CompanyKind::Sergeants, (12, 40), 0);
        let foe = raise(&mut app, 2, CompanyKind::Levy, (36, 46), 12);
        let hold = Intent { facing: Some(12), ..Intent::to(Task::Hold, Tile::new(36, 46).centre()) };
        give(&mut app, 2, PlayerCommand::Order { companies: vec![foe], intent: hold, queued: false });
        send(&mut app, 1, &[id], task, (64, 40));
        tick(&mut app, 900);
        assert_eq!(strength(&app, foe) < 16, fights, "{task:?}");
        // The fight done, it goes on to where it was sent.
        tick(&mut app, if fights { 900 } else { 0 });
        let anchor = part::<Route>(&app, id).anchor;
        assert!(dist(anchor, Tile::new(64, 40).centre()) < Fx::ONE, "{task:?} ended at {anchor:?}");
    }
}

#[test]
fn men_locked_in_a_fight_leave_it_on_the_tick_they_are_told() {
    let mut app = meadow(70);
    let ours = raise(&mut app, 1, CompanyKind::Sergeants, (30, 30), 0);
    let theirs = raise(&mut app, 2, CompanyKind::Sergeants, (38, 30), 8);
    send(&mut app, 1, &[ours], Task::Advance, (38, 30));
    send(&mut app, 2, &[theirs], Task::Advance, (30, 30));
    while !part::<Contact>(&app, ours).locked {
        tick(&mut app, 1);
    }
    tick(&mut app, 30);
    let before: Vec<V2> = men(&app, ours).iter().map(|m| m.1).collect();
    send(&mut app, 1, &[ours], Task::March, (10, 30));
    tick(&mut app, 1);
    let gone = men(&app, ours).iter().zip(&before).filter(|(a, b)| a.1.x < b.x).count();
    assert!(gone * 2 >= before.len(), "only {gone} turned away");
    tick(&mut app, 10);
    let away = men(&app, ours).iter().zip(&before).filter(|(a, b)| a.1.x < b.x - fx!("0.4")).count();
    assert!(away == strength(&app, ours), "only {away} got away: {:?}", men(&app, ours));
    tick(&mut app, 50);
    assert!(part::<Route>(&app, ours).anchor.x < Fx::from_num(28), "they were drawn back in");
}

#[test]
fn orders_queue_and_a_patrol_goes_round() {
    let mut app = meadow(60);
    let id = raise(&mut app, 1, CompanyKind::Turcopoles, (10, 10), 0);
    send(&mut app, 1, &[id], Task::Patrol, (30, 10));
    let back = Intent::to(Task::Patrol, Tile::new(30, 30).centre());
    give(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent: back, queued: true });
    let mut visits = [0, 0];
    for _ in 0..1500 {
        tick(&mut app, 1);
        for (n, p) in [(30, 10), (30, 30)].into_iter().enumerate() {
            let near = dist(part::<Route>(&app, id).anchor, Tile::new(p.0, p.1).centre()) < fx!("0.3");
            visits[n] += usize::from(near);
        }
    }
    assert!(visits.iter().all(|&v| v >= 3), "{visits:?}");
}

#[test]
fn a_company_mans_a_wall_by_its_stair_and_comes_down_again() {
    let mut app = meadow(60);
    for x in 24..40 {
        build(&mut app, 1, BuildingKind::Wall, (x, 30), 0);
    }
    build(&mut app, 1, BuildingKind::Stair, (31, 31), 0);
    let id = raise(&mut app, 1, CompanyKind::Crossbows, (31, 40), 12);
    let top = app.world().resource::<Works>().cell(Tile::new(34, 30)).unwrap().id;
    let intent = Intent { subject: top, ..Intent::to(Task::Occupy, Tile::new(34, 30).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    tick(&mut app, 500);
    let up = bodies(&app, id);
    assert!(up.iter().all(|b| b.layer == Layer::Walkway), "{up:?}");
    let mut tiles: Vec<Tile> = up.iter().map(|b| Tile::under(b.pos)).collect();
    tiles.sort_unstable();
    tiles.dedup();
    assert_eq!(tiles.len(), up.len(), "men stand on each other's feet on the wall");
    send(&mut app, 1, &[id], Task::March, (31, 45));
    tick(&mut app, 500);
    let down = bodies(&app, id);
    assert!(down.iter().all(|b| b.layer == Layer::Ground && b.pos.y > Fx::from_num(40)), "{down:?}");
}

#[test]
fn a_barge_takes_a_company_across() {
    let mut rows = vec!["....................".to_string(); 20];
    for row in &mut rows[8..14] {
        *row = "~~~~~~~~~~~~~~~~~~~~".into();
    }
    (rows[2], rows[17]) = ("..1.................".into(), ".................2..".into());
    let mut app = drawn(&rows.join("\n"));
    disarm(&mut app, 2);
    let hull = setup::raise_company(app.world_mut(), 1, CompanyKind::Barge, 1, Tile::new(10, 9).centre(), 0);
    let foot = raise(&mut app, 1, CompanyKind::Sergeants, (10, 5), 4);
    let intent = Intent { subject: hull, ..Intent::to(Task::Occupy, Tile::new(10, 9).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![foot], intent, queued: false });
    tick(&mut app, 200);
    let aboard = |app: &App| commands::men_of(app.world(), foot).iter().filter(|m| app.world().get::<Housed>(m.1).is_some()).count();
    assert_eq!(aboard(&app), 12);
    send(&mut app, 1, &[hull], Task::March, (10, 12));
    tick(&mut app, 120);
    assert_eq!(ask(&mut app, 1, PlayerCommand::Unload { host: hull, to: Tile::new(10, 14).centre() }), Ok(()));
    tick(&mut app, 100);
    assert_eq!(aboard(&app), 0);
    assert!(men(&app, foot).iter().all(|m| m.1.y >= Fx::from_num(14)), "{:?}", men(&app, foot));
}

#[test]
fn the_commander_rides_with_his_company() {
    let mut app = meadow(70);
    let id = raise(&mut app, 1, CompanyKind::Knights, (12, 12), 0);
    assert_eq!(ask(&mut app, 1, PlayerCommand::Ride { with: id, to: None }), Ok(()));
    send(&mut app, 1, &[id], Task::March, (55, 40));
    tick(&mut app, 500);
    let w = app.world_mut();
    let at = w.query::<(&Commander, &Owner, &Body)>().iter(w).find(|c| c.1.0 == 1).unwrap().2.pos;
    let gap = dist(at, part::<Route>(&app, id).anchor);
    assert!(gap < fx!("6"), "he is {gap} tiles from his men");
}

#[test]
fn the_commander_waits_where_his_men_went_up_the_wall() {
    let mut app = meadow(60);
    for x in 26..46 {
        build(&mut app, 1, BuildingKind::Wall, (x, 30), 0);
    }
    build(&mut app, 1, BuildingKind::Stair, (30, 31), 0);
    let id = raise(&mut app, 1, CompanyKind::Crossbows, (30, 40), 12);
    let top = app.world().resource::<Works>().cell(Tile::new(40, 30)).unwrap().id;
    assert_eq!(ask(&mut app, 1, PlayerCommand::Ride { with: id, to: None }), Ok(()));
    let intent = Intent { subject: top, ..Intent::to(Task::Occupy, Tile::new(40, 30).centre()) };
    ask(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false }).unwrap();
    tick(&mut app, 900);
    assert!(bodies(&app, id).iter().any(|b| b.layer == Layer::Walkway));
    let w = app.world_mut();
    let him = *w.query::<(&Commander, &Owner, &Body)>().iter(w).find(|c| c.1.0 == 1).unwrap().2;
    let gap = dist(him.pos, Tile::new(30, 32).centre());
    assert!(him.layer == Layer::Ground && him.pos.y > 31 && gap < fx!("3"), "{gap} tiles off: {him:?}");
}

#[test]
fn an_army_sent_round_a_wall_sets_off_at_once_and_arrives_whole() {
    let mut app = meadow(100);
    for y in 0..70 {
        build(&mut app, 1, BuildingKind::Palisade, (50, y), 0);
    }
    let ids: Vec<u64> = (0..12)
        .map(|n| raise(&mut app, 1, CompanyKind::Sergeants, (20 + n % 3 * 5, 15 + n / 3 * 9), 0))
        .collect();
    let before: Vec<Body> = ids.iter().flat_map(|&id| bodies(&app, id)).collect();
    send(&mut app, 1, &ids, Task::March, (75, 30));
    tick(&mut app, 2);
    let after: Vec<Body> = ids.iter().flat_map(|&id| bodies(&app, id)).collect();
    assert!(before.iter().zip(&after).all(|(a, b)| a.pos != b.pos), "somebody waited for a way");
    tick(&mut app, 1600);
    for &id in &ids {
        assert!(bodies(&app, id).iter().all(|b| b.pos.x > Fx::from_num(55)), "{:?}", part::<Route>(&app, id));
    }
}

#[test]
fn a_company_wheels_into_line_as_it_arrives() {
    let mut app = meadow(80);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (10, 20), 0);
    let intent = Intent { facing: Some(4), ..Intent::to(Task::March, Tile::new(50, 20).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![id], intent, queued: false });
    // Forty tiles at two a second, and half a second to dress the ranks.
    tick(&mut app, 20 * 20 + 10);
    let route = part::<Route>(&app, id);
    assert!(route.arrived);
    for (slot, (_, at)) in men(&app, id).into_iter().enumerate() {
        let off = (0..12)
            .map(|s| battle_line::slot_at(route.anchor, 4, Shape::Line, s, 12, route.files, battle_line::pitch(CompanyKind::Sergeants)))
            .map(|p| dist(p, at))
            .min()
            .unwrap();
        assert!(off < fx!("0.3"), "man {slot} is {off} from any place");
    }
}

#[test]
fn set_spears_come_up_for_any_order_that_moves_them() {
    let mut app = meadow(70);
    let id = raise(&mut app, 1, CompanyKind::SpearGuard, (30, 30), 0);
    let brace = PlayerCommand::Drill { companies: vec![id], drill: Drill::Brace };
    let hold = |at: V2, facing: u8, queued: bool| PlayerCommand::Order {
        companies: vec![id],
        intent: Intent { facing: Some(facing), ..Intent::to(Task::Hold, at) },
        queued,
    };
    tick(&mut app, 40);
    ask(&mut app, 1, brace.clone()).unwrap();
    let at = part::<Route>(&app, id).anchor;
    let braced = |app: &App| part::<DrillState>(app, id).drill == Drill::Brace;

    ask(&mut app, 1, hold(at, 0, false)).unwrap();
    tick(&mut app, 40);
    assert!(braced(&app), "told to stay where they are, they rose");

    ask(&mut app, 1, hold(at, 8, false)).unwrap();
    tick(&mut app, 60);
    assert_eq!((braced(&app), part::<Route>(&app, id).heading), (false, 8), "they never turned about");

    ask(&mut app, 1, brace.clone()).unwrap();
    let there = Tile::new(40, 30).centre();
    ask(&mut app, 1, hold(there, 0, false)).unwrap();
    tick(&mut app, 300);
    assert!(dist2(part::<Route>(&app, id).anchor, there) < 1, "they never went");

    send(&mut app, 1, &[id], Task::March, (20, 30));
    tick(&mut app, 60);
    ask(&mut app, 1, brace).unwrap();
    let halted = part::<Route>(&app, id);
    assert!(halted.arrived && halted.anchor.x > 21, "{halted:?}");
    tick(&mut app, 60);
    assert_eq!(part::<Route>(&app, id).anchor, halted.anchor, "set spears walked on");

    ask(&mut app, 1, hold(there, 0, true)).unwrap();
    tick(&mut app, 400);
    assert!(dist2(part::<Route>(&app, id).anchor, there) < 1, "the order in line was never taken up");
}

#[test]
fn a_house_that_goes_up_among_the_men_does_not_keep_them() {
    for over in 0..3 {
        let mut app = meadow(70);
        let id = raise(&mut app, 1, CompanyKind::Sergeants, (30, 30), 0);
        tick(&mut app, 40);
        let men = men(&app, id);
        // Over the foremost, over the last, and over the standard.
        let on = [men[0].1, men[men.len() - 1].1, part::<Route>(&app, id).anchor][over];
        let at = Tile::under(on);
        build(&mut app, 1, BuildingKind::Mill, (at.tx, at.ty), 0);
        send(&mut app, 1, &[id], Task::March, (50, 45));
        tick(&mut app, 25 * TICKS_PER_SECOND);
        let there = Tile::new(50, 45).centre();
        let left = bodies(&app, id).iter().filter(|b| dist(b.pos, there) > 6).count();
        assert_eq!(left, 0, "{left} men left behind, mill over {over}");
    }
}

#[test]
fn nobody_is_left_below_when_companies_cross_a_tower() {
    let mut app = meadow(60);
    for tx in (0..29).chain(32..60) {
        build(&mut app, 1, BuildingKind::Wall, (tx, 30), 0);
    }
    build(&mut app, 1, BuildingKind::Tower, (29, 29), 0);
    let ids = [(24, 38), (30, 38), (36, 38), (30, 43)].map(|at| raise(&mut app, 1, CompanyKind::SpearGuard, at, 0));
    tick(&mut app, 40);
    send(&mut app, 1, &ids, Task::March, (44, 8));
    tick(&mut app, 90 * 20);
    let below: Vec<V2> = ids.iter().flat_map(|&id| bodies(&app, id)).map(|b| b.pos).filter(|p| p.y > 20).collect();
    assert!(below.is_empty(), "left behind: {below:?}");
}

#[test]
fn two_companies_in_one_alley_do_not_melt_together() {
    let mut app = meadow(50);
    // A lane one tile wide between two rows of houses.
    for ty in (12..36).step_by(2) {
        build(&mut app, 1, BuildingKind::House, (18, ty), 0);
        build(&mut app, 1, BuildingKind::House, (21, ty), 0);
    }
    let ids = [(20, 5), (20, 42)].map(|at| raise(&mut app, 1, CompanyKind::SpearGuard, at, 0));
    tick(&mut app, 40);
    for (id, at) in ids.into_iter().zip([(20, 22), (20, 25)]) {
        send(&mut app, 1, &[id], Task::March, at);
    }
    tick(&mut app, 45 * 20);
    let at: Vec<V2> = ids.iter().flat_map(|&id| bodies(&app, id)).map(|b| b.pos).collect();
    let on_one = |n: usize| at[n + 1..].iter().filter(|b| dist(at[n], **b) < fx!("0.17")).count();
    assert!((0..at.len()).map(on_one).sum::<usize>() <= 2, "{at:?}");
}

/// How many of these men stand inside a comrade of another company, summed over
/// the seconds of a march.
fn pressed(app: &mut App, ids: &[u64], seconds: usize) -> usize {
    let mut sum = 0;
    for _ in 0..seconds {
        tick(app, 20);
        let at: Vec<Vec<V2>> = ids.iter().map(|&id| bodies(app, id).iter().map(|b| b.pos).collect()).collect();
        for (n, mine) in at.iter().enumerate() {
            let others = || at.iter().enumerate().filter(|(m, _)| *m != n).flat_map(|(_, a)| a);
            sum += mine.iter().filter(|p| others().any(|q| dist(**p, *q) < fx!("0.45"))).count();
        }
    }
    sum
}

#[test]
fn companies_on_one_road_march_abreast() {
    let mut app = meadow(120);
    // Two rows of houses with a gap, so that all bend round the same corners.
    for (tx, gap) in [(40, 60), (70, 20)] {
        for ty in (0..90).step_by(2).filter(|ty| !(gap..gap + 8).contains(ty)) {
            build(&mut app, 1, BuildingKind::House, (tx, ty), 0);
        }
    }
    let ids = [30, 31, 32].map(|y| raise(&mut app, 1, CompanyKind::Knights, (12, y), 0));
    tick(&mut app, 40);
    for id in ids {
        send(&mut app, 1, &[id], Task::March, (106, 34));
    }
    let men: usize = ids.iter().map(|&id| bodies(&app, id).len()).sum();
    let sum = pressed(&mut app, &ids, 60);
    assert!(sum * 20 < men * 60, "{sum} of {} looks at a man", men * 60);
}

#[test]
fn men_cut_off_by_a_wall_go_round_it() {
    let mut app = meadow(60);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (30, 28), 0);
    tick(&mut app, 20);
    for tx in 20..=40 {
        build(&mut app, 1, BuildingKind::Wall, (tx, 32), 0);
    }
    for (n, (_, e)) in commands::men_of(app.world(), id).into_iter().enumerate().skip(6) {
        let x = Fx::from_num(28 + n as i64 % 6);
        app.world_mut().get_mut::<Body>(e).unwrap().pos = V2::new(x, fx!("34.5"));
    }
    send(&mut app, 1, &[id], Task::March, (30, 16));
    tick(&mut app, 40 * 20);
    let there = Tile::new(30, 16).centre();
    let left: Vec<V2> = bodies(&app, id).iter().map(|b| b.pos).filter(|&p| dist(p, there) > 6).collect();
    assert!(left.is_empty(), "still behind the wall: {left:?}");
}

#[test]
fn halted_men_step_out_of_what_is_built_over_them() {
    let mut app = meadow(70);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (30, 30), 0);
    tick(&mut app, 40);
    build(&mut app, 1, BuildingKind::Tower, (29, 29), 0);
    tick(&mut app, 12 * 20);
    let within = |b: &Body| (29..32).contains(&Tile::under(b.pos).tx) && (29..32).contains(&Tile::under(b.pos).ty);
    assert_eq!(bodies(&app, id).iter().filter(|b| within(b)).count(), 0, "men stand in the stone of the tower");
}

#[test]
fn a_company_halted_against_a_house_finds_room_for_every_man() {
    let mut app = meadow(40);
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (8, 20), 0);
    build(&mut app, 1, BuildingKind::Shrine, (15, 18), 0);
    app.world_mut().resource_mut::<CommandQueue>().0.push((
        1,
        PlayerCommand::Order {
            companies: vec![id],
            intent: Intent { facing: Some(formation::heading_of(V2::new(fx!("1"), fx!("0")))), ..Intent::to(Task::March, Tile::new(19, 20).centre()) },
            queued: false,
        },
    ));
    tick(&mut app, 25 * 20);
    assert!(part::<Route>(&app, id).arrived);
    let at = bodies(&app, id);
    for (n, a) in at.iter().enumerate() {
        assert!(at[n + 1..].iter().all(|b| dist(a.pos, b.pos) > fx!("0.4")), "{:?}", at.iter().map(|b| b.pos).collect::<Vec<_>>());
    }
}

#[test]
fn companies_sent_one_after_another_to_one_place_do_not_stand_in_each_others_ranks() {
    use CompanyKind::*;
    for walls in [false, true] {
        let mut app = meadow(70);
        if walls {
            for x in (26..56).filter(|x| *x != 40) {
                build(&mut app, 1, BuildingKind::Wall, (x, 22), 0);
            }
        }
        let kinds = [Knights, Knights, Sergeants, Ram, Knights, Crossbows];
        let ids: Vec<u64> =
            kinds.iter().enumerate().map(|(n, &k)| raise(&mut app, 1, k, (10 + 10 * n as i32, 58), 0)).collect();
        for &id in &ids {
            send(&mut app, 1, &[id], Task::March, (40, 32));
            tick(&mut app, 20);
        }
        tick(&mut app, 60 * 20);
        for (n, &a) in ids.iter().enumerate() {
            assert!(part::<Route>(&app, a).arrived, "{:?} never got there", kinds[n]);
            for (m, &b) in ids.iter().enumerate().skip(n + 1) {
                let near = bodies(&app, a).iter().map(|p| bodies(&app, b).iter().map(|q| dist(p.pos, q.pos)).min().unwrap()).min().unwrap();
                let room = (pitch(kinds[n]) + pitch(kinds[m])) / 2;
                assert!(near > room * fx!("0.7"), "{:?} and {:?} stand {near} apart, walls: {walls}", kinds[n], kinds[m]);
            }
        }
    }
}
