//! Bread and water: where an army can go, and what it is worth when it arrives.

mod war;

use saladin_protocol::*;
use saladin_sim::supply::WELL_RADIUS;
use saladin_sim::water::{THIRST_MAX, THIRSTY};
use saladin_sim::*;
use war::*;

fn supply(app: &bevy_app::App, company: u64) -> Supply {
    *get::<Supply>(app.world(), company).unwrap()
}

fn march(app: &mut bevy_app::App, player: u64, companies: Vec<u64>, x: i32, y: i32) {
    let intent = Intent::to(Task::March, at(x, y));
    order(app, player, PlayerCommand::Order { companies, intent, queued: false });
}

#[test]
fn an_army_eats_far_from_home_and_a_camp_ends_the_bill() {
    let map = Country::of('.', 160).put(&[('1', 8, 8), ('2', 150, 150)]).map();
    let mut app = begin(map, &[0, 1]);
    let near = host(&mut app, 1, CompanyKind::Sergeants, 1, 20, 8)[0];
    secs(&mut app, 4);
    let full = stock(&app, 1, Good::Food);
    assert_eq!(supply(&app, near).strain, Fx::ZERO);
    secs(&mut app, 60);
    assert_eq!(stock(&app, 1, Good::Food), full, "a garrison at home was billed");

    let far = host(&mut app, 1, CompanyKind::Sergeants, 5, 120, 8);
    secs(&mut app, 60);
    let eaten = full - stock(&app, 1, Good::Food);
    assert!(supply(&app, far[0]).strain > Fx::ONE);
    assert!((60..260).contains(&eaten), "five companies in the field ate {eaten} in a minute");

    build(&mut app, 1, BuildingKind::Camp, 124, 8);
    secs(&mut app, 4);
    let before = stock(&app, 1, Good::Food);
    secs(&mut app, 60);
    assert_eq!(stock(&app, 1, Good::Food), before);
    assert_eq!(supply(&app, far[0]).strain, Fx::ZERO);
}

#[test]
fn an_empty_larder_takes_the_heart_out_of_men_in_the_field_only() {
    let map = Country::of('.', 160).put(&[('1', 8, 8), ('2', 150, 150)]).map();
    let mut app = begin(map, &[0, 1]);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::NONE;
    let home = host(&mut app, 1, CompanyKind::Sergeants, 1, 16, 8)[0];
    let field = host(&mut app, 1, CompanyKind::Sergeants, 1, 120, 8)[0];
    secs(&mut app, 4);
    let nerve = |app: &bevy_app::App, id| get::<Nerve>(app.world(), id).unwrap().now;
    assert_eq!((supply(&app, field).fed, nerve(&app, field)), (Fx::ZERO, fx!("60")));
    assert_eq!((supply(&app, home).fed, nerve(&app, home)), (Fx::ONE, fx!("100")));
    // Grain will do when there is no bread.
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add(Good::Grain, 100);
    secs(&mut app, 60);
    assert_eq!(supply(&app, field).fed, Fx::ONE);
    assert!(stock(&app, 1, Good::Grain) < 100 && stock(&app, 1, Good::Grain) >= 0);
}

#[test]
fn a_famine_empties_the_town_and_then_the_ranks_and_bread_ends_it() {
    let map = Country::of('.', 100).put(&[('1', 20, 20), ('2', 80, 80)]).map();
    let mut app = begin(map, &[0, 1]);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::NONE;
    get_mut::<Policy>(app.world_mut(), 1).unwrap().ration = Ration::Full;
    let band = host(&mut app, 1, CompanyKind::Sergeants, 1, 30, 20)[0];
    let door = get::<Route>(app.world(), band).unwrap().anchor;
    for _ in 0..50 {
        setup::spawn_settler(app.world_mut(), 1, door);
    }
    let heads = |app: &mut bevy_app::App| app.world_mut().query::<&Owner>().iter(app.world()).count();
    let men = |app: &bevy_app::App| commands::men_of(app.world(), band).len();
    let (people, whole) = (heads(&mut app), men(&app));
    let famine = |app: &bevy_app::App| get::<Famine>(app.world(), 1).unwrap().0;

    secs(&mut app, 50);
    assert_eq!((men(&app), supply(&app, band).fed), (whole, Fx::ONE), "the garrison eats last");
    secs(&mut app, 60);
    assert_eq!((men(&app), supply(&app, band).fed), (whole, Fx::ZERO), "{} s", famine(&app));
    secs(&mut app, 240);
    assert!(men(&app) < whole && men(&app) >= companies::COMPANY_MIN, "{} of {whole} stayed", men(&app));
    assert!(heads(&mut app) + 20 < people, "{people} were there and {} are", heads(&mut app));

    let worst = famine(&app);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add(Good::Food, 4000);
    secs(&mut app, 60);
    assert!(famine(&app) <= worst - 100, "{worst} s and then {}", famine(&app));
    secs(&mut app, 180);
    let left = men(&app);
    assert_eq!((famine(&app), supply(&app, band).fed), (0, Fx::ONE));
    secs(&mut app, 60);
    assert_eq!(men(&app), left, "they went with full bowls");
}

#[test]
fn a_town_well_waters_its_own_soldiers() {
    let map = Country::of('d', 160).put(&[('1', 20, 20), ('2', 20, 140)]).map();
    let mut app = begin(map, &[0, 1]);
    build(&mut app, 1, BuildingKind::Well, 60, 60);
    let ours = host(&mut app, 1, CompanyKind::Sergeants, 1, 63, 60)[0];
    let theirs = host(&mut app, 2, CompanyKind::Levy, 1, 60, 69)[0];
    for id in [ours, theirs] {
        get_mut::<Supply>(app.world_mut(), id).unwrap().thirst = fx!("50");
    }
    secs(&mut app, 4);
    assert!(supply(&app, ours).thirst < fx!("50"), "{:?}", supply(&app, ours));
    assert!(supply(&app, theirs).thirst > fx!("50"), "an enemy drank at the town's well");
}

#[test]
fn a_held_well_feeds_and_waters_its_own_side_and_nobody_else() {
    let map = Country::of('d', 160).put(&[('1', 20, 20), ('2', 20, 140), ('W', 80, 80)]).map();
    let mut app = begin(map, &[0, 1]);
    let well = site(&mut app, SiteKind::Well, 0);
    // One store halfway carries the chain to it.
    build(&mut app, 1, BuildingKind::Camp, 50, 50);
    let ours = host(&mut app, 1, CompanyKind::Sergeants, 1, 84, 80)[0];
    let theirs = host(&mut app, 2, CompanyKind::Levy, 1, 80, 89)[0];
    for id in [ours, theirs] {
        get_mut::<Supply>(app.world_mut(), id).unwrap().thirst = fx!("50");
    }
    secs(&mut app, 4);
    assert!(supply(&app, ours).thirst < fx!("50") && supply(&app, theirs).thirst < fx!("50"), "an open well is anybody's");
    cede(&mut app, well, 1);
    for id in [ours, theirs] {
        get_mut::<Supply>(app.world_mut(), id).unwrap().thirst = fx!("50");
    }
    secs(&mut app, 4);
    assert!(supply(&app, ours).thirst < fx!("50"));
    assert!(supply(&app, theirs).thirst > fx!("50"), "an enemy drank at a held well");
    assert_eq!((supply(&app, ours).source, supply(&app, ours).strain), (well, Fx::ZERO));
    let outside = host(&mut app, 1, CompanyKind::Sergeants, 1, 80 + WELL_RADIUS.to_num::<i32>() + 40, 80)[0];
    secs(&mut app, 4);
    assert!(supply(&app, outside).strain > Fx::ZERO);
}

#[test]
fn a_dry_march_loses_to_an_equal_rested_force() {
    // The rested wait by a lake; the others come straight across the desert.
    let map = Country::of('d', 220).put(&[('1', 8, 8), ('2', 210, 210)]).fill('=', 206..210, 20..24).map();
    let mut app = begin(map, &[0, 1]);
    let dry = host(&mut app, 1, CompanyKind::Turcopoles, 1, 14, 8)[0];
    let fresh = host(&mut app, 2, CompanyKind::Turcopoles, 1, 202, 22)[0];
    build(&mut app, 2, BuildingKind::Camp, 198, 10);
    march(&mut app, 1, vec![dry], 184, 60);
    let mut thirsty_at = None;
    for s in 0..240 {
        secs(&mut app, 1);
        if supply(&app, dry).thirst >= THIRSTY && thirsty_at.is_none() {
            thirsty_at = Some(s);
        }
    }
    assert!((50..70).contains(&thirsty_at.unwrap()), "thirsty after {thirsty_at:?} s");
    assert_eq!(supply(&app, dry).thirst, THIRST_MAX);
    assert_eq!(supply(&app, fresh).thirst, Fx::ZERO);
    // Trade man for man: the dry break while the others still stand.
    let mut nerve = [dry, fresh].map(|id| get::<Nerve>(app.world(), id).unwrap().now);
    let loss = nerve::loss_per_man(8, Fx::ONE);
    while nerve.iter().all(|&n| n >= nerve::NERVE_BREAK) {
        nerve = nerve.map(|n| n - loss);
    }
    assert!(nerve[0] < nerve::NERVE_BREAK && nerve[1] >= nerve::NERVE_BREAK, "{nerve:?}");
}

#[test]
fn thirsty_men_march_slower_and_a_water_train_spares_them() {
    let map = Country::of('d', 200).put(&[('1', 8, 8), ('2', 8, 190)]).map();
    let mut app = begin(map, &[0, 1]);
    let run = host(&mut app, 2, CompanyKind::Archers, 2, 100, 100);
    get_mut::<Supply>(app.world_mut(), run[0]).unwrap().thirst = fx!("90");
    march(&mut app, 2, vec![run[0]], 160, 100);
    march(&mut app, 2, vec![run[1]], 160, 104);
    secs(&mut app, 20);
    let east = |app: &bevy_app::App, id| get::<Route>(app.world(), id).unwrap().anchor.x;
    let (slow, quick) = (east(&app, run[0]), east(&app, run[1]));
    assert!(quick - slow > Fx::ONE, "{slow} {quick}");

    get_mut::<Cause>(app.world_mut(), 2).unwrap().answered = Some(Call::WaterTrain);
    secs(&mut app, 4);
    assert_eq!(supply(&app, run[0]).thirst, Fx::ZERO);
    secs(&mut app, 30);
    assert_eq!(supply(&app, run[0]).thirst, Fx::ZERO);
}

#[test]
fn men_aboard_a_ship_drink_from_its_casks() {
    let map = Country::of('d', 120).put(&[('1', 20, 20), ('2', 20, 100)]).fill('~', 86..104, 50..70).map();
    let mut app = begin(map, &[0, 1]);
    let [ashore, aboard] = [70, 80].map(|x| host(&mut app, 1, CompanyKind::Sergeants, 1, x, 60)[0]);
    let barge = setup::raise_company(app.world_mut(), 1, CompanyKind::Barge, 1, at(92, 60), 0);
    for (_, man) in commands::men_of(app.world(), aboard) {
        app.world_mut().entity_mut(man).insert(Housed { host: barge });
    }
    let was = [ashore, aboard].map(|id| supply(&app, id).thirst);
    secs(&mut app, 10);
    let now = [ashore, aboard].map(|id| supply(&app, id).thirst);
    assert!(now[0] > was[0] && now[1] == was[1], "{was:?} then {now:?}");
}

#[test]
fn men_shut_in_starve_and_only_a_cistern_keeps_them_from_thirst() {
    let map = Country::of('.', 100).put(&[('1', 20, 20), ('2', 80, 80)]).map();
    let mut app = begin(map, &[0, 1]);
    let camp = build(&mut app, 1, BuildingKind::Camp, 50, 20);
    let keep = {
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Owner, &Building)>();
        q.iter(w).find(|(_, o, b)| o.0 == 1 && b.kind == BuildingKind::Keep).unwrap().0.0
    };
    for (x, y) in [(20, 20), (51, 21)] {
        for (dx, dy) in [(12, 0), (-12, 0), (0, 12), (0, -12)] {
            host(&mut app, 2, CompanyKind::SpearGuard, 1, x + dx, y + dy);
        }
    }
    let mut inside = Vec::new();
    for host_id in [camp, keep] {
        let id = host(&mut app, 1, CompanyKind::Sergeants, 1, 40, 40)[0];
        for (_, man) in commands::men_of(app.world(), id) {
            app.world_mut().entity_mut(man).insert(Housed { host: host_id });
        }
        let at = get::<Building>(app.world(), host_id).unwrap().centre();
        let stays = Order { task: Task::Occupy, subject: host_id, ..Order::stand(at, 0, 0) };
        *get_mut::<Orders>(app.world_mut(), id).unwrap() = Orders::stand(stays);
        inside.push(id);
    }
    // The company the realm began with would make the ring round the Keep too thin.
    let first = {
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Owner, &Company)>();
        q.iter(w).filter(|(id, o, _)| o.0 == 1 && !inside.contains(&id.0)).map(|(id, ..)| id.0).next().unwrap()
    };
    order(&mut app, 1, PlayerCommand::Disband { company: first });
    secs(&mut app, 20);
    let [camped, kept] = [inside[0], inside[1]].map(|id| supply(&app, id));
    assert_eq!((camped.fed, kept.fed), (Fx::ZERO, Fx::ZERO));
    assert!(camped.thirst > Fx::ZERO && kept.thirst == Fx::ZERO);
}
