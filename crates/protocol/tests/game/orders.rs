//! What players may ask for, and what they are told when they may not.

use crate::common::*;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece};
use saladin_protocol::*;
use saladin_sim::*;

fn stock(app: &bevy_app::App, player: u64) -> Goods {
    get::<Treasury>(app.world(), player).unwrap().0
}

fn rich(app: &mut bevy_app::App, player: u64) {
    get_mut::<Treasury>(app.world_mut(), player).unwrap().0 = Goods([2000; 9]);
}

#[test]
fn nobody_orders_another_players_men_or_speaks_for_the_relay() {
    let mut app = field();
    let (mine, his) = (companies(&mut app, 1)[0], companies(&mut app, 2)[0]);
    // Everybody has found his place in the ranks.
    tick(&mut app, 100);
    let before = men(&app, his);
    assert_eq!(ask(&mut app, 1, march(vec![his], 20, 20)), Err(Why::NotYours));
    assert_eq!(ask(&mut app, 1, march(vec![mine, his], 20, 20)), Ok(()), "his own men still go");
    assert_eq!(men(&app, his), before);
    assert_eq!(ask(&mut app, 1, C::Pause(true)), Err(Why::NotYours));
    assert_eq!(ask(&mut app, 1, C::Steward { player: 2 }), Err(Why::NotYours));
    assert_eq!(ask(&mut app, 1, C::Disband { company: his }), Err(Why::NotYours));
    let again = C::Begin(MatchSetup { map: app.world().resource::<Map>().spec(), rules: Rules::ALL, seats: vec![seat(1, 0)] });
    assert_eq!(ask(&mut app, 0, again), Err(Why::NotNow), "a match began twice");
    let long = C::Refill { companies: vec![mine; commands::MAX_LIST + 1], on: true };
    assert_eq!(ask(&mut app, 1, long), Err(Why::TooMany));
}

#[test]
fn a_company_splits_and_joins_without_gaining_anything() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    let whole = men(&app, id).len();
    let led = commands::strength_led(app.world_mut(), 1).0;
    get_mut::<Nerve>(app.world_mut(), id).unwrap().now = fx!("40");
    ask(&mut app, 1, C::Split { company: id, men: 5 }).unwrap();
    let parts = companies(&mut app, 1);
    assert_eq!(parts.len(), 2);
    assert_eq!(commands::strength_led(app.world_mut(), 1).0, led);
    assert_eq!((men(&app, parts[0]).len(), men(&app, parts[1]).len()), (whole - 5, 5));
    assert_eq!(get::<Nerve>(app.world(), parts[1]).unwrap().now, fx!("40"), "a split laundered fear");

    get_mut::<Nerve>(app.world_mut(), parts[1]).unwrap().now = fx!("100");
    ask(&mut app, 1, C::Merge { into: id, from: vec![parts[1]] }).unwrap();
    assert_eq!(companies(&mut app, 1), [id]);
    assert_eq!(men(&app, id).len(), whole);
    let nerve = get::<Nerve>(app.world(), id).unwrap().now;
    assert!(nerve > fx!("60") && nerve < fx!("70"), "nerve is not the men's mean: {nerve}");

    let mut picked: Vec<u64> = men(&app, id).iter().step_by(3).map(|m| m.0).collect();
    picked.sort_unstable();
    ask(&mut app, 1, C::Detach { men: picked.clone() }).unwrap();
    let new = *companies(&mut app, 1).last().unwrap();
    let mut got: Vec<u64> = men(&app, new).iter().map(|m| m.0).collect();
    got.sort_unstable();
    assert_eq!(got, picked);
    assert_eq!(ask(&mut app, 1, C::Split { company: new, men: 3 }), Err(Why::TooFew));
}

#[test]
fn only_like_companies_close_together_join() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    let at = get::<Route>(app.world(), id).unwrap().anchor;
    let far = raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 6, Tile::new(40, 10).centre(), 0);
    let knights = raise_company(app.world_mut(), 1, CompanyKind::Knights, 6, at, 0);
    let many = raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 20, at, 0);
    let mut join = |x| ask(&mut app, 1, C::Merge { into: id, from: vec![x] });
    assert_eq!(join(far), Err(Why::TooFar));
    assert_eq!(join(knights), Err(Why::WrongKind));
    assert_eq!(join(many), Err(Why::TooMany));
}

#[test]
fn queued_orders_are_carried_out_in_turn_and_a_patrol_goes_round() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    let go = |task, x, y, queued| C::Order {
        companies: vec![id],
        intent: Intent::to(task, Tile::new(x, y).centre()),
        queued,
    };
    ask(&mut app, 1, go(Task::Patrol, 20, 14, false)).unwrap();
    ask(&mut app, 1, go(Task::Patrol, 26, 14, true)).unwrap();
    let mut seen = [0; 2];
    let mut last = 9;
    for _ in 0..1600 {
        tick(&mut app, 1);
        let x = get::<Orders>(app.world(), id).unwrap().now.at.x;
        let now = usize::from(x > Fx::from_num(23));
        if now != last {
            seen[now] += 1;
            last = now;
        }
    }
    assert!(seen[0] >= 2 && seen[1] >= 2, "the patrol stopped: {seen:?}");
    for _ in 0..7 {
        assert_eq!(ask(&mut app, 1, go(Task::March, 30, 30, true)), Ok(()));
    }
    assert_eq!(ask(&mut app, 1, go(Task::March, 30, 30, true)), Err(Why::QueueFull));
    ask(&mut app, 1, go(Task::March, 12, 20, false)).unwrap();
    assert!(get::<Orders>(app.world(), id).unwrap().queue.is_empty());
}

#[test]
fn a_probe_and_the_command_always_agree() {
    let mut app = field();
    rich(&mut app, 1);
    let mut both = [0; 2];
    for kind in [BuildingKind::House, BuildingKind::Farm, BuildingKind::Fishery, BuildingKind::Tower, BuildingKind::Mill] {
        for (x, y) in [(8, 8), (12, 4), (18, 18), (50, 50), (0, 0), (59, 59), (13, 5)] {
            let at = Tile::new(x, y);
            let said = check_build_of(&app, kind, at);
            let done = ask(&mut app, 1, C::Build { kind, at, facing: 0 });
            assert_eq!(done, said.map_err(Why::Place), "{kind:?} at {at:?}");
            both[usize::from(said.is_ok())] += 1;
        }
    }
    assert!(both[0] > 0 && both[1] > 0);
}

fn check_build_of(app: &bevy_app::App, kind: BuildingKind, at: Tile) -> Result<(), Fault> {
    commands::check_build(app.world(), 1, kind, at, 0)
}

#[test]
fn a_blueprint_costs_nothing_blocks_nobody_and_is_undone_whole() {
    let mut app = field();
    // With no builders allowed, a drawing stays a drawing.
    ask(&mut app, 1, C::SetLabour { shares: [1, 1, 1, 1, 0] }).unwrap();
    let before = stock(&app, 1);
    let line = |x| C::Draw {
        kind: BuildingKind::Palisade,
        corners: vec![Tile::new(x, 2), Tile::new(x, 20), Tile::new(x + 6, 20)],
        thick: 1,
        towers: false,
            level: 1,
    };
    ask(&mut app, 1, line(14)).unwrap();
    ask(&mut app, 1, line(18)).unwrap();
    let ids = plans(&mut app);
    assert_eq!(ids.len(), 25 + 25 - 3, "the second line drew over the first");
    assert_eq!(stock(&app, 1), before);
    assert_eq!(ask(&mut app, 1, C::Build { kind: BuildingKind::House, at: Tile::new(14, 3), facing: 0 }), Err(Why::Place(Fault::Occupied)));
    assert_eq!(ask(&mut app, 2, C::Cancel { building: ids[0], whole: true }), Err(Why::NotYours));

    let id = companies(&mut app, 1)[0];
    ask(&mut app, 1, march(vec![id], 30, 10)).unwrap();
    tick(&mut app, 700);
    assert!(men(&app, id).iter().all(|(_, p)| p.x > Fx::from_num(25)), "a drawing stopped a company");

    ask(&mut app, 1, C::Cancel { building: ids[0], whole: true }).unwrap();
    assert_eq!(plans(&mut app).len(), 22);
}

fn plans(app: &mut bevy_app::App) -> Vec<u64> {
    let w = app.world_mut();
    let mut ids: Vec<u64> = w.query::<(&GameId, &Raising)>().iter(w).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn raising_is_paid_whole_capped_and_refunded() {
    let mut app = field();
    let hall = raise_piece(app.world_mut(), 1, BuildingKind::Barracks, Tile::new(14, 14), 0, 1);
    let raise = |kind, count| C::Raise { at: hall, kind, count };
    assert!(matches!(ask(&mut app, 1, raise(CompanyKind::Sergeants, 1)), Err(Why::Lacks(..))));
    assert_eq!(ask(&mut app, 1, raise(CompanyKind::Archers, 1)), Err(Why::WrongKind), "the other side's men");
    assert_eq!(ask(&mut app, 1, raise(CompanyKind::Knights, 1)), Err(Why::WrongKind), "in the wrong hall");
    rich(&mut app, 1);
    let before = stock(&app, 1);
    assert_eq!(ask(&mut app, 1, raise(CompanyKind::Sergeants, 9)), Err(Why::StrengthCap));
    assert_eq!(get::<Yard>(app.world(), hall).unwrap().queue.len(), 5, "one company stands, four may be led and two for pay");
    let hired: Vec<bool> = get::<Yard>(app.world(), hall).unwrap().queue.iter().map(|m| m.hired).collect();
    assert_eq!(hired, [false, false, false, true, true]);
    for _ in 0..5 {
        ask(&mut app, 1, C::CancelRaise { at: hall, index: 0 }).unwrap();
    }
    assert_eq!(stock(&app, 1), before);
}

#[test]
fn a_levy_takes_settlers_and_gives_them_back() {
    let mut app = field();
    let count = |app: &mut bevy_app::App| {
        let w = app.world_mut();
        w.query::<(&Owner, &Settler)>().iter(w).filter(|(o, _)| o.0 == 1).count()
    };
    let at_first = count(&mut app);
    ask(&mut app, 1, C::Levy { count: 6 }).unwrap();
    assert_eq!(count(&mut app), at_first - 6);
    let levy = *companies(&mut app, 1).last().unwrap();
    assert_eq!(men(&app, levy).len(), 6);
    assert_eq!(ask(&mut app, 1, C::Levy { count: 16 }), Err(Why::TooFew));
    ask(&mut app, 1, C::Dismiss { company: levy }).unwrap();
    assert_eq!(count(&mut app), at_first);
}

#[test]
fn a_levy_called_out_of_the_keep_marches_off() {
    let mut app = field();
    ask(&mut app, 1, C::Alarm { on: true }).unwrap();
    tick(&mut app, 40 * 20);
    let inside = |app: &mut bevy_app::App| app.world_mut().query::<(&Settler, &Housed)>().iter(app.world()).count();
    assert!(inside(&mut app) >= 6, "the bell brought {} in", inside(&mut app));
    ask(&mut app, 1, C::Levy { count: 6 }).unwrap();
    let levy = *companies(&mut app, 1).last().unwrap();
    let was = men(&app, levy)[0].1;
    let to = Tile::under(was.add(V2::new(fx!("9"), fx!("9"))));
    send(&mut app, 1, &[levy], Task::March, (to.tx, to.ty));
    tick(&mut app, 15 * 20);
    for (id, at, ..) in men(&app, levy) {
        assert!(dist(at, to.centre()) < 5, "{id} is still at {at:?}, bound for {to:?}");
    }
}

#[test]
fn gifts_go_to_allies_and_shrink_on_the_road() {
    let map = GameMap::from_ascii(&format!("1.......2.......3{}", "\n.................".repeat(16)));
    let mut app = begun(map, vec![seat(1, 0), seat(2, 0), seat(3, 1)]);
    let had = stock(&app, 2).get(Good::Wood);
    let gift = |to, amount| C::Tribute { to, good: Good::Wood, amount };
    ask(&mut app, 1, gift(2, 100)).unwrap();
    assert_eq!(stock(&app, 2).get(Good::Wood), had + 90);
    assert_eq!(ask(&mut app, 1, gift(3, 10)), Err(Why::WrongKind));
    assert!(matches!(ask(&mut app, 1, gift(2, 9999)), Err(Why::Lacks(Good::Wood, _))));
    assert_eq!(ask(&mut app, 1, gift(2, -50)), Err(Why::Nothing));
}

#[test]
fn the_last_team_standing_wins_and_the_fallen_only_signal() {
    let mut app = field();
    ask(&mut app, 2, C::Capitulate).unwrap();
    let m = app.world().resource::<Match>().clone();
    assert_eq!((m.phase, m.winner), (Phase::Over, Some(0)));
    let at = app.world().resource::<Tick>().0;
    tick(&mut app, 5);
    assert_eq!(app.world().resource::<Tick>().0, at, "time ran on after the end");
}

#[test]
fn a_paused_match_stands_still_and_goes_on() {
    let mut app = field();
    let id = companies(&mut app, 1)[0];
    ask(&mut app, 1, march(vec![id], 30, 30)).unwrap();
    ask(&mut app, 0, C::Pause(true)).unwrap();
    let (h, place) = (hash(&app), men(&app, id));
    tick(&mut app, 20);
    assert_eq!((hash(&app), men(&app, id)), (h, place));
    assert_eq!(ask(&mut app, 1, march(vec![id], 5, 5)), Err(Why::NotNow));
    ask(&mut app, 0, C::Pause(false)).unwrap();
    tick(&mut app, 3);
    assert_ne!(hash(&app), h);
}

#[test]
fn allies_share_sight_and_rivals_do_not() {
    let mut app = field();
    tick(&mut app, 20);
    let v = app.world().resource::<Vision>();
    let (mine, his) = (Tile::new(8, 8).centre(), Tile::new(51, 51).centre());
    assert!(v.sees(0, mine) && !v.sees(0, his) && v.sees(1, his) && !v.sees(1, mine));
}

#[test]
fn companies_beyond_the_strength_of_a_realm_serve_until_the_gold_is_gone() {
    let mut app = field();
    for n in 0..6 {
        let id = raise(&mut app, 1, CompanyKind::Sergeants, (14 + n * 4, 20), 0);
        get_mut::<Company>(app.world_mut(), id).unwrap().hired = n >= 3;
    }
    let gold = |app: &bevy_app::App| stock(app, 1).get(Good::Gold);
    let led = |app: &mut bevy_app::App| commands::strength_led(app.world_mut(), 1);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add(Good::Gold, 400);
    let (over, had) = (led(&mut app), gold(&app));
    let owed = saladin_sim::companies::hire_pay(over.0 - over.1);
    assert!(owed > 0, "{over:?}");
    tick(&mut app, 60 * TICKS_PER_SECOND);
    let paid = had - gold(&app);
    assert!((owed - 25..=owed + 5).contains(&paid), "{paid} of {owed} gold, and some tax came in");
    assert_eq!(led(&mut app).0, over.0, "nobody leaves while he is paid");
    let left = gold(&app);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add(Good::Gold, -left);
    get_mut::<Policy>(app.world_mut(), 1).unwrap().tax = Tax::None;
    let companies = companies(&mut app, 1);
    tick(&mut app, 120 * TICKS_PER_SECOND);
    let (now, cap) = led(&mut app);
    assert!(now < over.0 && now > cap - Fx::ONE, "{now} men's strength of {cap}");
    assert_eq!(men(&app, companies[0]).len(), 12, "the oldest company was never touched");
    assert!(companies.iter().all(|&id| get::<Company>(app.world(), id).is_none_or(|c| !c.hired)), "there is room for those who stayed");
}
