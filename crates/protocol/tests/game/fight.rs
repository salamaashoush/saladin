//! Position, weight and nerve.

use crate::common::*;
use bevy_app::App;
use saladin_protocol::save::{Loaded, save};
use saladin_protocol::systems::{Wound, Wounds};
use saladin_protocol::*;
use saladin_sim::*;

fn drill(app: &mut App, player: u64, company: u64, drill: Drill) {
    give(app, player, PlayerCommand::Drill { companies: vec![company], drill });
}

fn stand(app: &mut App, player: u64, company: u64, at: (i32, i32), facing: u8) {
    let intent = Intent { facing: Some(facing), ..Intent::to(Task::Hold, Tile::new(at.0, at.1).centre()) };
    give(app, player, PlayerCommand::Order { companies: vec![company], intent, queued: false });
}

fn hp(app: &App, company: u64) -> i32 {
    commands::men_of(app.world(), company).iter().map(|m| app.world().get::<Health>(m.1).unwrap().hp).sum()
}

fn broken(app: &App, company: u64) -> bool {
    get::<Nerve>(app.world(), company).is_none_or(|n| n.breaks > 0)
}

/// Fight until one of two has run; whether it was the second.
fn decide(app: &mut App, a: u64, b: u64) -> bool {
    for _ in 0..3000 {
        tick(app, 1);
        if broken(app, a) || broken(app, b) {
            return !broken(app, a);
        }
    }
    panic!("nobody ran");
}

#[test]
fn the_same_men_win_from_behind_and_not_from_the_front() {
    let mut wins = [0, 0];
    for from_behind in [false, true] {
        for run in 0..24 {
            let mut app = meadow(70);
            let held = raise(&mut app, 2, CompanyKind::SpearGuard, (36, 30), 0);
            stand(&mut app, 2, held, (36, 30), 0);
            drill(&mut app, 2, held, Drill::Brace);
            tick(&mut app, 1 + run);
            let (x, facing) = if from_behind { (25, 0) } else { (46, 8) };
            let ours = raise(&mut app, 1, CompanyKind::SpearGuard, (x, 30), facing);
            send(&mut app, 1, &[ours], Task::Advance, (36, 30));
            wins[usize::from(from_behind)] += usize::from(decide(&mut app, ours, held));
        }
    }
    assert!(wins[1] >= 20, "won {} of 24 from behind", wins[1]);
    assert!(wins[0] <= 6, "won {} of 24 against a braced front", wins[0]);
}

#[test]
fn a_charge_breaks_loose_foot_and_breaks_on_set_spears() {
    let mut harm = Vec::new();
    for (ride, brace) in [(false, false), (true, false), (true, true)] {
        let mut app = meadow(70);
        let foot = raise(&mut app, 2, CompanyKind::SpearGuard, (44, 30), if brace { 8 } else { 0 });
        stand(&mut app, 2, foot, (44, 30), if brace { 8 } else { 0 });
        if brace {
            drill(&mut app, 2, foot, Drill::Brace);
        }
        let horse = raise(&mut app, 1, CompanyKind::Knights, (30, 30), 0);
        tick(&mut app, 25);
        send(&mut app, 1, &[horse], Task::Advance, (44, 30));
        if ride {
            drill(&mut app, 1, horse, Drill::Charge);
        }
        let (h, f) = (hp(&app, horse), hp(&app, foot));
        while !part::<Contact>(&app, horse).locked {
            tick(&mut app, 1);
        }
        tick(&mut app, 20);
        harm.push((h - hp(&app, horse), f - hp(&app, foot)));
    }
    let [walked, loose, set] = harm[..] else { unreachable!() };
    assert!(loose.1 > walked.1 * 2, "a charge did {} and a walk {}", loose.1, walked.1);
    assert!(set.1 < loose.1 / 2 && set.0 > loose.0 * 2, "against set spears {set:?}, against loose foot {loose:?}");
}

#[test]
fn a_charge_needs_room_to_gather_way() {
    let struck = |from: i32| {
        let mut app = meadow(70);
        let foot = raise(&mut app, 2, CompanyKind::Sergeants, (44, 30), 0);
        stand(&mut app, 2, foot, (44, 30), 0);
        let horse = raise(&mut app, 1, CompanyKind::Knights, (from, 30), 0);
        tick(&mut app, 1);
        send(&mut app, 1, &[horse], Task::Attack, (44, 30));
        send(&mut app, 1, &[horse], Task::Advance, (44, 30));
        drill(&mut app, 1, horse, Drill::Charge);
        let mut last = hp(&app, foot);
        for _ in 0..200 {
            tick(&mut app, 1);
            let now = hp(&app, foot);
            if now < last {
                return last - now;
            }
            last = now;
        }
        0
    };
    assert!(struck(30) > struck(41) * 2, "from afar {}, from hard by {}", struck(30), struck(41));
}

#[test]
fn volleys_into_a_melee_hit_friends_too() {
    let mut app = meadow(70);
    let ours = raise(&mut app, 1, CompanyKind::Sergeants, (36, 30), 0);
    // A ram strikes no man, so whoever bleeds beside it was hit from behind.
    let ram = raise(&mut app, 2, CompanyKind::Ram, (39, 30), 8);
    let bows = raise(&mut app, 1, CompanyKind::Crossbows, (31, 30), 0);
    let whole = hp(&app, ours);
    send(&mut app, 1, &[ours, bows], Task::Advance, (39, 30));
    tick(&mut app, 400);
    assert!(hp(&app, ram) < company_def(CompanyKind::Ram).hp, "nobody touched the ram");
    assert!(hp(&app, ours) < whole, "no bolt ever strayed");
}

#[test]
fn a_company_runs_before_half_of_it_is_dead_and_rallies_out_of_danger() {
    let mut app = meadow(90);
    build(&mut app, 2, BuildingKind::Store, (80, 80), 0);
    let weak = raise(&mut app, 2, CompanyKind::Levy, (40, 40), 10);
    let strong = raise(&mut app, 1, CompanyKind::Sergeants, (32, 32), 2);
    send(&mut app, 1, &[strong], Task::Attack, (40, 40));
    let intent = Intent { subject: weak, ..Intent::to(Task::Attack, Tile::new(40, 40).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![strong], intent, queued: false });
    while !broken(&app, weak) {
        tick(&mut app, 1);
    }
    let left = strength(&app, weak);
    assert!((8..=12).contains(&left), "ran with {left} of 16 left");
    assert_eq!(ask(&mut app, 2, march(vec![weak], 10, 10)), Err(Why::Broken));
    send(&mut app, 1, &[strong], Task::March, (10, 10));
    let from = part::<Route>(&app, weak).anchor;
    tick(&mut app, 200);
    let to = part::<Route>(&app, weak).anchor;
    let home = Tile::new(80, 80).centre();
    assert!(dist(to, home) + fx!("8") < dist(from, home), "they did not run home");
    let mut waited = 0;
    while part::<Nerve>(&app, weak).broken {
        tick(&mut app, 20);
        waited += 1;
        assert!(waited < 60, "they never rallied");
    }
    assert_eq!(ask(&mut app, 2, march(vec![weak], 70, 70)), Ok(()));
}

#[test]
fn a_company_that_breaks_twice_is_gone_and_some_come_home() {
    let mut app = meadow(60);
    build(&mut app, 2, BuildingKind::Store, (50, 50), 0);
    let id = raise(&mut app, 2, CompanyKind::Sergeants, (20, 20), 0);
    let e = entity(app.world(), id).unwrap();
    let settlers = |app: &mut App| {
        let w = app.world_mut();
        w.query::<(&Settler, &Owner)>().iter(w).filter(|s| s.1.0 == 2).count()
    };
    for _ in 0..2 {
        app.world_mut().get_mut::<Nerve>(e).unwrap().now = Fx::ONE;
        tick(&mut app, 8);
        if let Some(mut n) = app.world_mut().get_mut::<Nerve>(e) {
            (n.now, n.last_blow) = (fx!("60"), 0);
        }
        tick(&mut app, 8);
    }
    assert!(get::<Company>(app.world(), id).is_none(), "it still stands");
    assert_eq!(settlers(&mut app), 6);
    let tally = part::<Tally>(&app, 2);
    assert_eq!((tally.shattered, tally.lost), (1, 6));
}

#[test]
fn friends_waver_when_a_company_beside_them_runs() {
    let mut app = meadow(60);
    let near = raise(&mut app, 1, CompanyKind::Sergeants, (20, 20), 0);
    let far = raise(&mut app, 1, CompanyKind::Sergeants, (50, 50), 0);
    let runs = raise(&mut app, 1, CompanyKind::Levy, (20, 28), 0);
    let e = entity(app.world(), runs).unwrap();
    app.world_mut().get_mut::<Nerve>(e).unwrap().now = Fx::ONE;
    tick(&mut app, 4);
    assert!(part::<Nerve>(&app, near).now < fx!("90"));
    assert_eq!(part::<Nerve>(&app, far).now, fx!("100"));
}

fn commander(app: &mut App, player: u64) -> (u64, Commander) {
    let w = app.world_mut();
    let (id, _, c) = w.query::<(&GameId, &Owner, &Commander)>().iter(w).find(|c| c.1.0 == player).unwrap();
    (id.0, *c)
}

#[test]
fn a_fallen_commander_shakes_his_men_and_is_bought_back() {
    let mut app = meadow(60);
    let (lord, _) = commander(&mut app, 2);
    let at = part::<Body>(&app, lord).pos;
    let guard = raise(&mut app, 2, CompanyKind::SpearGuard, (50, 50), 0);
    assert!(dist(at, Tile::new(50, 50).centre()) < fx!("20"));
    let gold = part::<Treasury>(&app, 2).0.get(Good::Gold);
    get_mut::<Treasury>(app.world_mut(), 2).unwrap().0.add(Good::Gold, 150);
    app.world_mut().resource_mut::<Wounds>().0.push(Wound { to: lord, by: 0, hurt: 100_000 });
    tick(&mut app, 4);
    assert!(matches!(commander(&mut app, 2).1.fate, Fate::Captive { .. }));
    assert!(part::<Nerve>(&app, guard).now <= fx!("82"));
    tick(&mut app, 80 * TICKS_PER_SECOND);
    assert!(matches!(commander(&mut app, 2).1.fate, Fate::Captive { .. }));
    tick(&mut app, 12 * TICKS_PER_SECOND);
    assert_eq!(commander(&mut app, 2).1.fate, Fate::Free);
    assert_eq!(part::<Treasury>(&app, 2).0.get(Good::Gold), gold);
}

#[test]
fn horse_archers_told_to_keep_away_wear_down_foot_that_cannot_catch_them() {
    let mut app = meadow(90);
    let riders = raise(&mut app, 1, CompanyKind::Turkmens, (50, 45), 0);
    let foot = raise(&mut app, 2, CompanyKind::SpearGuard, (60, 45), 8);
    let mut lap = 0;
    for t in 0..2400 {
        if t % 10 == 0 && strength(&app, foot) > 0 && strength(&app, riders) > 0 {
            let (us, them) = (part::<Route>(&app, riders).anchor, part::<Route>(&app, foot).anchor);
            let tile = |p: V2| (Tile::under(p).tx, Tile::under(p).ty);
            send(&mut app, 2, &[foot], Task::Advance, tile(us));
            if dist(us, them) < fx!("4.5") {
                // Round the field, always to the corner ahead.
                let corner = |n: usize| [(20, 20), (70, 20), (70, 70), (20, 70)][n % 4];
                let at = Tile::new(corner(lap).0, corner(lap).1).centre();
                if dist(us, at) < fx!("8") {
                    lap += 1;
                }
                send(&mut app, 1, &[riders], Task::March, corner(lap));
            } else if dist(us, them) > fx!("6") {
                send(&mut app, 1, &[riders], Task::Advance, tile(them));
            }
        }
        tick(&mut app, 1);
    }
    let (theirs, ours) = (strength(&app, foot), strength(&app, riders));
    assert!(theirs <= 8 && ours >= 6, "{ours} riders of 10 left, {theirs} foot of 12");
}

/// Two armies of every kind with their commanders, thrown at each other.
fn battle() -> App {
    let mut app = meadow(80);
    let mut armies = [Vec::new(), Vec::new()];
    for (p, army) in armies.iter_mut().enumerate() {
        let kinds: Vec<CompanyKind> = CompanyKind::ALL
            .iter()
            .copied()
            .filter(|&k| {
                let d = company_def(k);
                d.domain == Domain::Land && d.side.is_none_or(|s| (s == Faction::Crusader) == (p == 0))
            })
            .collect();
        for (n, kind) in kinds.into_iter().enumerate() {
            let x = if p == 0 { 28 } else { 52 };
            army.push(raise(&mut app, p as u64 + 1, kind, (x, 16 + 7 * n as i32), if p == 0 { 0 } else { 8 }));
        }
        give(&mut app, p as u64 + 1, PlayerCommand::Ride { with: army[1], to: None });
    }
    for (p, army) in armies.iter().enumerate() {
        send(&mut app, p as u64 + 1, army, Task::Advance, (40, 40));
    }
    app
}

fn whims(app: &mut App, t: u64) {
    for player in 1..=2 {
        let ids = companies(app, player);
        let Some(&id) = ids.get((t / 40) as usize % ids.len().max(1)) else { continue };
        match t % 160 {
            40 => drill(app, player, id, Drill::Charge),
            80 => drill(app, player, id, Drill::Brace),
            120 => send(app, player, &[id], Task::Withdraw, (10, 10)),
            0 => send(app, player, &ids, Task::Advance, (40, 40)),
            _ => {}
        }
    }
}

#[test]
fn a_battle_is_the_same_on_every_machine_and_from_a_save_in_the_middle() {
    let (mut a, mut b) = (battle(), battle());
    let mut fell = 0;
    for t in 0..1200 {
        for app in [&mut a, &mut b] {
            whims(app, t);
            tick(app, 1);
        }
        fell += a.world().resource::<Chronicle>().0.iter().filter(|e| matches!(e, Event::Fell { .. })).count();
        assert_eq!(hash(&a), hash(&b), "parted at {t}");
        if t == 260 {
            assert!(fell > 0, "the save was to fall in the middle of the fight");
            let bytes = save(a.world_mut());
            let mut fresh = crate::common::app();
            let map = a.world().resource::<Map>().0.clone();
            Loaded::read(&bytes).unwrap().restore(fresh.world_mut(), map).unwrap();
            b = fresh;
        }
    }
    assert!(fell > 20, "{fell} fell");
}

#[test]
fn a_company_leaves_alone_whom_it_cannot_get_at_and_goes_on() {
    let mut app = meadow(70);
    // A carter who has got himself into the middle of a block of houses.
    for (x, y) in (0..3).flat_map(|y| (0..3).map(move |x| (28 + 2 * x, 27 + 2 * y))) {
        build(&mut app, 2, BuildingKind::House, (x, y), 0);
    }
    let man = setup::spawn_settler(app.world_mut(), 2, Tile::new(20, 50).centre());
    let e = entity(app.world(), man).unwrap();
    app.world_mut().entity_mut(e).remove::<Settler>().insert(Caravan {
        from: 0,
        to: 0,
        load: Goods::default(),
        route: Vec::new(),
        next: 0,
    });
    get_mut::<Body>(app.world_mut(), man).unwrap().pos = Tile::new(31, 30).centre();
    let id = raise(&mut app, 1, CompanyKind::Sergeants, (15, 34), 0);
    send(&mut app, 1, &[id], Task::Advance, (52, 34));
    tick(&mut app, 45 * 20);
    let at = part::<Route>(&app, id).anchor;
    assert!(at.x > Fx::from_num(50), "still at {at:?} with {:?}", part::<Contact>(&app, id));
}

#[test]
fn a_wagon_can_be_cut_down() {
    let mut app = meadow(70);
    let wagon = setup::spawn_settler(app.world_mut(), 2, Tile::new(30, 30).centre());
    let e = entity(app.world(), wagon).unwrap();
    app.world_mut().entity_mut(e).remove::<Settler>().insert(Caravan {
        from: 0,
        to: 0,
        load: Goods::default(),
        route: Vec::new(),
        next: 0,
    });
    let riders = raise(&mut app, 1, CompanyKind::Turcopoles, (18, 30), 0);
    let intent = Intent { subject: wagon, ..Intent::to(Task::Attack, Tile::new(30, 30).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![riders], intent, queued: false });
    tick(&mut app, 400);
    assert!(entity(app.world(), wagon).is_none(), "{:?}", part::<Contact>(&app, riders));
}

/// Seconds from the first blow until the second of two companies runs or the first does.
fn holds_for(kinds: [CompanyKind; 2], from: (i32, i32), stands: bool) -> i32 {
    let mut total = 0;
    for n in 0..5 {
        let mut app = meadow(70);
        // Luck goes by a man's number.
        for _ in 0..n {
            raise(&mut app, 1, CompanyKind::Levy, (5, 5), 0);
        }
        let ours = raise(&mut app, 1, kinds[0], from, 0);
        let foe = raise(&mut app, 2, kinds[1], (36, 35), 8);
        if stands {
            stand(&mut app, 2, foe, (36, 35), 8);
        } else {
            send(&mut app, 2, &[foe], Task::Advance, (30, 35));
        }
        tick(&mut app, 2);
        send(&mut app, 1, &[ours], Task::Advance, (36, 35));
        if company_def(kinds[0]).role == Role::Horse {
            drill(&mut app, 1, ours, Drill::Charge);
        }
        let whole = hp(&app, ours) + hp(&app, foe);
        let mut met = None;
        for t in 0..3000 {
            tick(&mut app, 1);
            if hp(&app, ours) + hp(&app, foe) < whole {
                met = met.or(Some(t));
            }
            if broken(&app, ours) || broken(&app, foe) {
                total += t - met.unwrap();
                break;
            }
        }
    }
    total / 5 / 20
}

#[test]
fn a_front_holds_long_enough_to_answer_it_and_a_charge_from_behind_does_not_wait() {
    let even = holds_for([CompanyKind::Sergeants, CompanyKind::SpearGuard], (27, 35), false);
    assert!((25..=45).contains(&even), "an even front stands {even} s");
    let behind = holds_for([CompanyKind::Knights, CompanyKind::SpearGuard], (50, 35), true);
    assert!(behind <= 8, "men ridden down from behind stand {behind} s");
}

#[test]
fn a_charge_throws_men_down_and_horses_keep_their_own_room() {
    let mut app = meadow(70);
    let foe = raise(&mut app, 2, CompanyKind::SpearGuard, (40, 35), 8);
    let riders = raise(&mut app, 1, CompanyKind::Knights, (22, 35), 0);
    let intent = Intent { subject: foe, ..Intent::to(Task::Attack, Tile::new(40, 35).centre()) };
    give(&mut app, 1, PlayerCommand::Order { companies: vec![riders], intent, queued: false });
    drill(&mut app, 1, riders, Drill::Charge);
    let (mut thrown, mut most_down, mut tight, mut looked) = (0, 0, 0, 0);
    let mut before: Vec<(u64, V2)> = Vec::new();
    for _ in 0..200 {
        tick(&mut app, 1);
        let w = app.world();
        thrown += w.resource::<Chronicle>().0.iter().filter(|e| matches!(e, Event::Thrown { .. })).count();
        let lying: Vec<(u64, V2)> = commands::men_of(w, foe)
            .iter()
            .filter(|m| w.get::<Soldier>(m.1).unwrap().down > 0)
            .map(|m| (m.0, w.get::<Body>(m.1).unwrap().pos))
            .collect();
        for (id, at) in &lying {
            if let Some(was) = before.iter().find(|b| b.0 == *id) {
                assert_eq!(was.1, *at, "a man walks lying down");
            }
        }
        most_down = most_down.max(lying.len());
        before = lying;
        let horse: Vec<V2> = commands::men_of(w, riders).iter().map(|m| w.get::<Body>(m.1).unwrap().pos).collect();
        for (n, a) in horse.iter().enumerate() {
            for b in &horse[n + 1..] {
                looked += 1;
                tight += usize::from(dist(*a, *b) < company_def(CompanyKind::Knights).radius * fx!("1.4"));
            }
        }
    }
    assert!(thrown >= 4 && most_down >= 3, "{thrown} thrown, {most_down} at once");
    assert!(tight * 100 <= looked, "{tight} of {looked} pairs of horses stood in each other");
    let up = commands::men_of(app.world(), foe).iter().filter(|m| app.world().get::<Soldier>(m.1).unwrap().down == 0).count();
    assert!(up > 0 || strength(&app, foe) == 0);
}
