//! What a player across the table would notice about the opponent.

use bevy_app::App;
use bevy_ecs::prelude::With;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::rows::digests;
use saladin_protocol::save::{Loaded, save};
use saladin_protocol::setup::{raise_company, raise_piece, spawn_settler};
use saladin_protocol::systems::bot::{says, story};
use saladin_protocol::*;
use saladin_sim::sight::Memory;
use saladin_sim::mind::{self, Goal, Method, Plan, PlannedStep, Reason, Step, Test};
use saladin_sim::planner::castle::{self, Plot};
use saladin_sim::*;
use std::sync::Arc;

const SECOND: u64 = TICKS_PER_SECOND;
const SIDE: i32 = 112;

fn t(x: i32, y: i32) -> Tile {
    Tile::new(x, y)
}

fn hard(persona: Persona) -> Control {
    Control::Bot { difficulty: Difficulty::Hard, persona }
}

fn meadow(put: &[(i32, i32, i32, i32, char)]) -> GameMap {
    let mut rows = vec![vec!['.'; SIDE as usize]; SIDE as usize];
    for &(x, y, w, h, c) in put {
        for row in rows.iter_mut().skip(y as usize).take(h as usize) {
            row[x as usize..(x + w) as usize].fill(c);
        }
    }
    rows[16][16] = '1';
    rows[95][95] = '2';
    rows[95][16] = '3';
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    GameMap::from_ascii(&art.join("\n"))
}

/// Player 1 in the north-west corner, player 2 in the south-east, and a third,
/// on the side of whoever `team` says, in the south-west.
fn field(map: GameMap, who: &[(Control, u8)]) -> App {
    let seats = (1..)
        .zip(who)
        .map(|(player, &(control, team))| SeatSetup {
            player,
            name: format!("Salama {player}"),
            faction: if player == 2 { Faction::Ayyubid } else { Faction::Crusader },
            team,
            control,
        })
        .collect();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(map)));
    push(&mut app, 0, C::Begin(setup));
    run(&mut app, 1);
    app
}

fn against(control: Control) -> App {
    field(meadow(&[]), &[(control, 0), (Control::Human, 1)])
}

fn push(app: &mut App, player: u64, c: C) {
    app.world_mut().resource_mut::<CommandQueue>().0.push((player, c));
}

fn run(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        step(app.world_mut());
        let broken = invariants::check(app.world());
        assert!(broken.is_empty(), "tick {}: {broken:?}", app.world().resource::<Tick>().0);
    }
}

fn company(app: &mut App, player: u64, kind: CompanyKind, x: i32, y: i32) -> u64 {
    raise_company(app.world_mut(), player, kind, usize::from(company_def(kind).men), t(x, y).centre(), 0)
}

fn army(app: &mut App, player: u64, kind: CompanyKind, n: i32, x: i32, y: i32) -> Vec<u64> {
    (0..n).map(|i| company(app, player, kind, x + i % 3 * 5, y + i / 3 * 5)).collect()
}

fn companies(app: &mut App, player: u64) -> Vec<u64> {
    let w = app.world_mut();
    let mut q = w.query_filtered::<(&GameId, &Owner), With<Company>>();
    let mut ids: Vec<u64> = q.iter(w).filter(|(_, o)| o.0 == player).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids
}

fn mind(app: &App, player: u64) -> &Mind {
    get::<Mind>(app.world(), player).unwrap()
}

fn goal(app: &App, player: u64) -> Option<(Goal, Method)> {
    mind(app, player).plan.as_ref().map(|p| (p.goal, p.method))
}

/// Where a company stands, if it still does.
fn at(app: &App, id: u64) -> Option<V2> {
    get::<Route>(app.world(), id).map(|r| r.anchor)
}

fn order(app: &App, id: u64) -> Order {
    get::<Orders>(app.world(), id).unwrap().now
}

/// Seconds until `done`, or none within `secs`.
fn within(app: &mut App, secs: u64, mut done: impl FnMut(&mut App) -> bool) -> Option<u64> {
    for n in 0..secs * 4 {
        if done(app) {
            return Some(n / 4);
        }
        run(app, SECOND / 4);
    }
    None
}

fn told(app: &App, player: u64) -> String {
    let lines: Vec<String> = story(app.world(), player).iter().map(|l| format!("{} {}", l.tick / SECOND, l.says)).collect();
    let w = app.world();
    let clock = (w.resource::<Match>().phase, w.resource::<Tick>().0 / SECOND);
    format!("{}\nnow {clock:?}: {:?}", lines.join("\n"), says(w, player))
}

/// A wall about the Keep of player 2, `out` tiles from it, with the gate at `gate`.
fn wall_in(app: &mut App, out: i32, gate: Tile, facing: u8) -> u64 {
    let id = raise_piece(app.world_mut(), 2, BuildingKind::Gatehouse, gate, facing, 1);
    let (from, to) = (95 - out, 95 + out);
    for n in from..=to {
        for at in [t(n, from), t(n, to), t(from, n), t(to, n)] {
            if app.world().resource::<Works>().cell(at).is_none() {
                raise_piece(app.world_mut(), 2, BuildingKind::Wall, at, 0, 3);
            }
        }
    }
    id
}

/// Player 1 has just had a good look at the castle of player 2.
fn look_at_castle(app: &mut App) {
    run(app, SECOND);
    let w = app.world_mut();
    let mut memory: Vec<Memory> = w
        .query::<(&GameId, &Owner, &Building, &Health)>()
        .iter(w)
        .filter(|(_, o, ..)| o.0 == 2)
        .map(|(id, _, b, h)| Memory {
            id: id.0,
            owner: 2,
            kind: b.kind,
            at: b.at,
            facing: b.facing,
            level: b.level,
            state: b.state,
            hp: h.hp,
            open: false,
        })
        .collect();
    memory.sort_unstable_by_key(|m| m.id);
    w.resource_mut::<Vision>().0[0].memory = memory;
    let tick = w.resource::<Tick>().0;
    let mut mind = get_mut::<Mind>(w, 1).unwrap();
    let rival = &mut mind.wits.rivals[0];
    (rival.seat, rival.sure, rival.seen) = (t(95, 95), true, tick);
}

#[test]
fn it_goes_for_the_gate_that_is_falling_down() {
    let mut app = against(hard(Persona::Besieger));
    let gate = raise_piece(app.world_mut(), 2, BuildingKind::Gatehouse, t(84, 94), 1, 1);
    for n in 84..=106 {
        for (x, y) in [(n, 84), (n, 106), (84, n), (106, n)] {
            if app.world().resource::<Works>().cell(t(x, y)).is_none() {
                raise_piece(app.world_mut(), 2, BuildingKind::Wall, t(x, y), 0, 3);
            }
        }
    }
    get_mut::<Health>(app.world_mut(), gate).unwrap().hp /= 8;
    army(&mut app, 1, CompanyKind::Sergeants, 6, 60, 88);
    company(&mut app, 1, CompanyKind::Ram, 58, 92);
    push(&mut app, 2, C::SetGate { building: gate, stance: GateStance::Shut });
    look_at_castle(&mut app);
    let struck = within(&mut app, 120, |a| {
        companies(a, 1).iter().any(|&c| order(a, c).task == Task::Attack && order(a, c).subject == gate)
    });
    assert!(struck.is_some(), "{}", told(&app, 1));
    let walls = companies(&mut app, 1).iter().map(|&c| order(&app, c)).filter(|o| o.subject != 0 && o.subject != gate).count();
    assert_eq!(walls, 0, "it hacks at sound walls beside a broken gate");
}

#[test]
fn it_climbs_a_low_wall_and_lets_the_others_in() {
    // Where rocks part the gate from the wall, all go over by the ladders.
    for rocks in [false, true] {
        let put: &[_] = if rocks { &[(84, 93, 1, 1, '#'), (84, 97, 1, 1, '#')] } else { &[] };
        let mut app = field(meadow(put), &[(hard(Persona::Besieger), 0), (Control::Human, 1)]);
        let gate = raise_piece(app.world_mut(), 2, BuildingKind::Gatehouse, t(84, 94), 1, 1);
        for n in 84..=106 {
            for at in [t(n, 84), t(n, 106), t(84, n), t(106, n)] {
                let free = app.world().resource::<Works>().cell(at).is_none();
                if free && app.world().resource::<Map>().passable(Domain::Land, at) {
                    raise_piece(app.world_mut(), 2, BuildingKind::Wall, at, 0, 1);
                }
            }
        }
        push(&mut app, 2, C::SetGate { building: gate, stance: GateStance::Shut });
        let host = army(&mut app, 1, CompanyKind::Sergeants, 4, 60, 88);
        look_at_castle(&mut app);
        let open = |a: &App| get::<Gate>(a.world(), gate).is_some_and(|g| g.open);
        let within_walls = |a: &App, id: u64| at(a, id).is_some_and(|p| p.x > 85 && p.x < 106 && p.y > 85 && p.y < 106);
        let mut opened = false;
        let came = within(&mut app, 420, |a| {
            opened |= open(a);
            host.iter().filter(|&&id| within_walls(a, id)).count() >= 3
        });
        assert!(came.is_some(), "rocks {rocks}: {:?}\n{}", host.iter().map(|&id| at(&app, id)).collect::<Vec<_>>(), told(&app, 1));
        assert_eq!(opened, !rocks);
    }
}

fn wagon(app: &mut App, x: i32, y: i32) -> u64 {
    let id = spawn_settler(app.world_mut(), 2, t(x, y).centre());
    let e = entity(app.world(), id).unwrap();
    app.world_mut().entity_mut(e).remove::<Settler>().insert(Caravan {
        from: 0,
        to: 0,
        load: Goods::default(),
        route: Vec::new(),
        next: 0,
    });
    id
}

#[test]
fn it_rides_down_a_caravan_nobody_guards_and_leaves_a_guarded_one() {
    for guarded in [false, true] {
        let mut app = against(hard(Persona::Raider));
        run(&mut app, 5 * SECOND);
        let riders = company(&mut app, 1, CompanyKind::Turcopoles, 46, 46);
        company(&mut app, 1, CompanyKind::Sergeants, 30, 30);
        let id = wagon(&mut app, 56, 50);
        if guarded {
            army(&mut app, 2, CompanyKind::SpearGuard, 4, 57, 52);
        }
        let hunted = within(&mut app, 12, |a| {
            get::<Orders>(a.world(), riders).is_some_and(|o| o.now.task == Task::Attack && o.now.subject == id)
        });
        assert_eq!(hunted.is_some(), !guarded, "guarded {guarded}: {}", told(&app, 1));
    }
}

#[test]
fn it_stands_at_home_when_a_stronger_enemy_comes_and_meets_a_weaker_one() {
    for (theirs, stands) in [(8, true), (1, false)] {
        let mut app = against(hard(Persona::Steward));
        let ours = army(&mut app, 1, CompanyKind::Sergeants, 2, 22, 22);
        let foes = army(&mut app, 2, if stands { CompanyKind::Mamluks } else { CompanyKind::Archers }, theirs, 34, 32);
        push(&mut app, 2, C::Order { companies: foes.clone(), intent: Intent::to(Task::Hold, t(29, 27).centre()), queued: false });
        let met = within(&mut app, 25, |a| {
            foes.iter().any(|&f| at(a, f).is_none_or(|f| ours.iter().any(|&c| order(a, c).task == Task::Attack && at(a, c).is_some_and(|p| dist(p, f) < 14))))
        });
        let out = ours.iter().filter_map(|&c| at(&app, c)).any(|p| dist(p, t(16, 16).centre()) > 26);
        assert!(!stands || !out, "{theirs} came and it ran out to them: {}", told(&app, 1));
        assert!(stands || met.is_some(), "it let one company do as it liked: {}", told(&app, 1));
        if stands {
            let plan = mind(&app, 1).plan.clone().unwrap();
            assert!(matches!(plan.reason, Reason::HomeThreatened { theirs } if theirs > 3), "{plan:?}");
        }
    }
}

/// The captain of the watch uses what stands idle, leaves alone what his lord has
/// sent somewhere, and puts everybody back.
#[test]
fn the_watch_meets_a_raid_and_goes_back_to_its_post() {
    let mut app = against(Control::Human);
    let sent = company(&mut app, 1, CompanyKind::Sergeants, 16, 24);
    push(&mut app, 1, C::Order { companies: vec![sent], intent: Intent::to(Task::March, t(16, 60).centre()), queued: false });
    company(&mut app, 1, CompanyKind::Sergeants, 24, 16);
    run(&mut app, 40);
    let posts: Vec<(u64, V2)> =
        companies(&mut app, 1).into_iter().filter(|&c| c != sent).map(|c| (c, at(&app, c).unwrap())).collect();
    let away = |a: &App, by: i32| posts.iter().filter(|(c, post)| at(a, *c).is_some_and(|p| dist(p, *post) > by)).count();
    push(&mut app, 1, C::Delegate(Deputies { watch: true, ..Default::default() }));
    let raiders = army(&mut app, 2, CompanyKind::Archers, 1, 31, 29);
    push(&mut app, 2, C::Order { companies: raiders.clone(), intent: Intent::to(Task::Hold, t(31, 29).centre()), queued: false });
    assert!(within(&mut app, 20, |a| away(a, 5) > 0).is_some(), "nobody went out: {:?}", mind(&app, 1));
    assert!(dist(at(&app, sent).unwrap(), t(16, 60).centre()) < 40, "it took a company its lord had sent off");
    let quiet = |a: &App| raiders.iter().all(|&r| at(a, r).is_none_or(|r| dist(r, t(16, 16).centre()) > 50));
    assert!(within(&mut app, 180, |a| quiet(a) && away(a, 4) == 0).is_some(), "they never went back: {:?}", mind(&app, 1).wits.duties);
}

#[test]
fn the_watch_stands_before_the_keep_against_too_many() {
    let mut app = against(Control::Human);
    let ours = company(&mut app, 1, CompanyKind::Sergeants, 6, 16);
    push(&mut app, 1, C::Delegate(Deputies { watch: true, ..Default::default() }));
    let host = army(&mut app, 2, CompanyKind::Mamluks, 8, 34, 32);
    push(&mut app, 2, C::Order { companies: host, intent: Intent::to(Task::Hold, t(29, 27).centre()), queued: false });
    let keep = t(17, 17).centre();
    let stands = |a: &App| at(a, ours).is_none_or(|p| dist(p, keep) < 14);
    assert!(within(&mut app, 20, |a| at(a, ours).is_some_and(|p| dist(p, keep) < 9 && p.x > keep.x)).is_some(), "it stayed behind the Keep: {:?}", at(&app, ours));
    assert!(within(&mut app, 30, |a| !stands(a)).is_none(), "it ran out to a host: {:?}", at(&app, ours));
}

#[test]
fn it_puts_its_bows_on_the_wall_against_a_host_and_calls_them_down_after() {
    let mut app = against(hard(Persona::Steward));
    for y in 8..=26 {
        let kind = if y == 17 { BuildingKind::Stair } else { BuildingKind::Wall };
        let x = if y == 17 { 27 } else { 28 };
        raise_piece(app.world_mut(), 1, kind, t(x, y), if y == 17 { 3 } else { 0 }, 1);
    }
    raise_piece(app.world_mut(), 1, BuildingKind::Wall, t(28, 17), 0, 1);
    let bows = company(&mut app, 1, CompanyKind::Crossbows, 22, 18);
    let host = army(&mut app, 2, CompanyKind::Mamluks, 8, 50, 17);
    push(&mut app, 2, C::Order { companies: host.clone(), intent: Intent::to(Task::Hold, t(42, 17).centre()), queued: false });
    let aloft = |a: &mut App| {
        let w = a.world_mut();
        w.query::<(&Member, &Body)>().iter(w).filter(|(m, b)| m.0 == bows && b.layer != Layer::Ground).count()
    };
    assert!(within(&mut app, 60, |a| aloft(a) > 5).is_some(), "nobody went up: {:?}", mind(&app, 1).wits.duties);
    for id in host {
        let men: Vec<_> = {
            let w = app.world_mut();
            w.query::<(bevy_ecs::prelude::Entity, &Member)>().iter(w).filter(|(_, m)| m.0 == id).map(|m| m.0).collect()
        };
        for m in men {
            app.world_mut().despawn(m);
        }
        if let Some(e) = entity(app.world(), id) {
            app.world_mut().despawn(e);
        }
    }
    let posted = |a: &App| mind(a, 1).wits.duties.iter().any(|d| d.post == saladin_sim::mind::Post::Parapet);
    assert!(within(&mut app, 90, |a| !posted(a)).is_some(), "they are still up there");
}

#[test]
fn it_digs_toward_whoever_digs_under_its_wall() {
    let mut app = against(hard(Persona::Steward));
    for n in 0..=28 {
        raise_piece(app.world_mut(), 1, BuildingKind::Wall, t(28, n), 0, 1);
        if n < 28 {
            raise_piece(app.world_mut(), 1, BuildingKind::Wall, t(n, 28), 0, 1);
        }
    }
    let mined = app.world().resource::<Works>().cell(t(28, 17)).unwrap().id;
    let ours = army(&mut app, 1, CompanyKind::Sergeants, 2, 14, 12);
    army(&mut app, 2, CompanyKind::Mamluks, 6, 38, 17);
    let sappers = company(&mut app, 2, CompanyKind::SpearGuard, 31, 17);
    let dig = Intent { subject: mined, ..Intent::to(Task::Attack, t(28, 17).centre()) };
    push(&mut app, 2, C::Order { companies: vec![sappers], intent: dig, queued: false });
    assert!(within(&mut app, 40, |a| get::<Mine>(a.world(), mined).is_some_and(|m| m.told)).is_some(), "nobody dug");
    let behind = |a: &mut App| ours.iter().any(|&c| at(a, c).is_some_and(|p| p.x < 28 && dist(p, t(27, 17).centre()) < 4));
    assert!(within(&mut app, 30, behind).is_some(), "nobody dug to meet them: {:?}", mind(&app, 1).wits.duties);
}

#[test]
fn a_thirsty_army_goes_to_water_before_anything_else() {
    let mut app = field(meadow(&[(60, 20, 5, 5, '=')]), &[(hard(Persona::Zealot), 0), (Control::Human, 1)]);
    let host = army(&mut app, 1, CompanyKind::Sergeants, 5, 62, 56);
    let parch = |a: &mut App| {
        for &c in &host {
            if let Some(mut s) = get_mut::<Supply>(a.world_mut(), c) {
                s.thirst = fx!("88");
            }
        }
    };
    let out = within(&mut app, 120, |a| {
        let plan = mind(a, 1).plan.as_ref();
        plan.is_some_and(|p| p.goal == Goal::Besiege && matches!(p.step().map(|s| s.step), Some(Step::Move { .. })))
    });
    assert!(out.is_some(), "it never set out: {}", told(&app, 1));
    let mut drinks = false;
    let drank = within(&mut app, 60, |a| {
        parch(a);
        let step = mind(a, 1).plan.as_ref().and_then(|p| p.step()).map(|s| s.step);
        drinks |= matches!(step, Some(Step::Drink { .. }));
        let map = a.world().resource::<Map>().clone();
        let wet = |p: V2| (-6..=6).any(|x| (-6..=6).any(|y| map.passable(Domain::Sea, Tile::under(p).step(x, y))));
        host.iter().filter_map(|&c| at(a, c)).filter(|&p| wet(p)).count() >= 3
    });
    assert!(drinks && drank.is_some(), "{}", told(&app, 1));
}

#[test]
fn it_falls_on_half_of_a_divided_army_and_not_on_the_whole() {
    let mut app = against(hard(Persona::Raider));
    let host = army(&mut app, 1, CompanyKind::Sergeants, 5, 28, 34);
    let half = army(&mut app, 2, CompanyKind::SpearGuard, 2, 62, 48);
    army(&mut app, 2, CompanyKind::SpearGuard, 7, 40, 96);
    company(&mut app, 1, CompanyKind::Turcopoles, 44, 86);
    company(&mut app, 1, CompanyKind::Turcopoles, 56, 62);
    let struck = within(&mut app, 60, |a| {
        let there: Vec<V2> = half.iter().filter_map(|&c| at(a, c)).collect();
        host.iter().filter_map(|&c| at(a, c)).filter(|&p| there.iter().any(|&f| dist(p, f) < 16)).count() >= 3
    });
    assert!(struck.is_some(), "{}", told(&app, 1));
    let split = mind(&app, 1).journal.iter().any(|j| matches!(j.reason, Reason::Divided { .. }));
    assert!(split, "{}", told(&app, 1));
}

#[test]
fn it_does_not_take_a_lone_company_with_an_army_behind_it_for_a_gift() {
    let mut app = against(hard(Persona::Steward));
    let host = army(&mut app, 1, CompanyKind::Sergeants, 3, 40, 40);
    let bait = company(&mut app, 2, CompanyKind::Archers, 66, 66);
    army(&mut app, 2, CompanyKind::Mamluks, 9, 68, 68);
    // It has seen what stands behind the bait.
    company(&mut app, 1, CompanyKind::Turcopoles, 60, 76);
    company(&mut app, 1, CompanyKind::Turcopoles, 76, 60);
    for _ in 0..60 {
        run(&mut app, SECOND);
        let near = at(&app, bait).map_or(0, |b| host.iter().filter_map(|&c| at(&app, c)).filter(|&p| dist(p, b) < 14).count());
        assert_eq!(near, 0, "{}", told(&app, 1));
    }
}

#[test]
fn it_knows_nothing_of_an_army_nobody_has_seen() {
    let mut app = against(hard(Persona::Zealot));
    army(&mut app, 2, CompanyKind::Mamluks, 6, 60, 20);
    let mut seen = 0;
    for _ in 0..40 {
        run(&mut app, SECOND);
        let known: Vec<u64> = mind(&app, 1).sightings.iter().map(|s| s.id).collect();
        for id in companies(&mut app, 2) {
            let sees = app.world().resource::<Vision>().spots(0, id);
            seen += u32::from(sees);
            assert!(sees || seen > 0 || !known.contains(&id), "it knows of {id} and nobody told it");
        }
        if seen > 0 {
            return;
        }
        assert!(known.is_empty() && !matches!(goal(&app, 1), Some((Goal::Meet, _))), "{}", told(&app, 1));
    }
}

#[test]
fn an_easy_opponent_wakes_up_later_than_a_hard_one() {
    let wakes = |difficulty| {
        let mut app = against(Control::Bot { difficulty, persona: Persona::Steward });
        run(&mut app, 10 * SECOND);
        let from = army(&mut app, 2, CompanyKind::Mamluks, 4, 36, 30);
        push(&mut app, 2, C::Order { companies: from, intent: Intent::to(Task::Hold, t(34, 30).centre()), queued: false });
        let mut ticks = 0;
        while !matches!(goal(&app, 1), Some((Goal::Meet, _))) {
            run(&mut app, 1);
            ticks += 1;
            assert!(ticks < 60 * SECOND, "{difficulty:?} never noticed");
        }
        ticks
    };
    let (easy, hard) = (wakes(Difficulty::Easy), wakes(Difficulty::Hard));
    assert!(hard * 2 < easy && hard <= 3 * SECOND, "easy after {easy} ticks, hard after {hard}");
}

#[test]
fn it_comes_when_an_ally_calls_for_help() {
    for called in [true, false] {
        let mut app = field(meadow(&[]), &[(hard(Persona::Besieger), 0), (Control::Human, 1), (Control::Human, 0)]);
        let host = army(&mut app, 1, CompanyKind::Sergeants, 6, 22, 30);
        army(&mut app, 2, CompanyKind::SpearGuard, 2, 30, 90);
        run(&mut app, 12 * SECOND);
        if called {
            push(&mut app, 3, C::Signal { at: t(20, 90).centre(), kind: SignalKind::Help });
        }
        let went = within(&mut app, 8, |a| matches!(goal(a, 1), Some((Goal::Relieve, _))));
        assert_eq!(went.is_some(), called, "{}", told(&app, 1));
        if called {
            let near = within(&mut app, 60, |a| host.iter().filter_map(|&c| at(a, c)).any(|p| p.y > 66));
            assert!(near.is_some(), "it said it would come and did not: {}", told(&app, 1));
        }
    }
}

#[test]
fn its_castle_never_shuts_its_own_people_in() {
    let ground = [(40, 0, 3, 40, '#'), (0, 44, 26, 3, '#'), (30, 6, 5, 5, '=')];
    for (n, map) in [meadow(&[]), meadow(&ground)].into_iter().enumerate() {
        let mut app = field(map, &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
        raise_piece(app.world_mut(), 1, BuildingKind::Store, t(22, 14), 0, 1);
        let mut astar = AStar::default();
        for minute in 0..14 {
            for _ in 0..30 {
                let mut t = get_mut::<Treasury>(app.world_mut(), 1).unwrap();
                for g in [Good::Wood, Good::Stone, Good::Food, Good::Gold] {
                    let short = 900 - t.0.get(g);
                    t.0.add(g, short.max(0));
                }
                // A lord with an army ends the match before his castle is done.
                for id in companies(&mut app, 1) {
                    push(&mut app, 1, C::Disband { company: id });
                }
                run(&mut app, 2 * SECOND);
                finish(&mut app);
            }
            assert!(app.world().resource::<Tick>().0 >= (minute + 1) * 60 * SECOND, "the match is over");
            let w = app.world();
            let to = t(80, 80);
            for from in [t(16, 21), t(21, 20), t(24, 18)] {
                if !w.resource::<Works>().may_stand(0, from, Layer::Ground, false) {
                    continue;
                }
                let [from, to] = [from, to].map(|t| Spot { at: t.centre(), layer: Layer::Ground });
                let way = systems::path_between(w, &mut astar, 0, CompanyKind::Sergeants, from, to);
                assert!(!way.is_empty(), "ground {n}, minute {minute}: shut in at {:?}", from.at);
            }
        }
        let w = app.world_mut();
        let of = |w: &mut bevy_ecs::prelude::World, k| w.query::<(&Owner, &Building)>().iter(w).filter(|(o, b)| o.0 == 1 && b.kind == k).count();
        assert!(of(w, BuildingKind::Wall) > 25, "ground {n}: no wall worth the name");
        assert!(of(w, BuildingKind::Gatehouse) >= 1, "ground {n}: no gate");
        assert!(of(w, BuildingKind::Tower) + of(w, BuildingKind::GreatTower) >= 2, "ground {n}: no tower");
        assert!(of(w, BuildingKind::Ditch) + of(w, BuildingKind::Stakes) > 8, "ground {n}: nothing before the gate");
    }
}

/// Everything laid out is built at once.
fn finish(app: &mut App) {
    let w = app.world_mut();
    let sites: Vec<(u64, u64, Building)> =
        w.query::<(&GameId, &Owner, &Building)>().iter(w).filter(|(_, _, b)| !b.standing()).map(|(id, o, b)| (id.0, o.0, *b)).collect();
    for (id, owner, b) in sites {
        push(app, owner, C::Cancel { building: id, whole: false });
        run(app, 1);
        if get::<Building>(app.world(), id).is_none() && commands::check_build(app.world(), owner, b.kind, b.at, b.facing).is_ok() {
            // What a tower or a gate replaces in a wall goes first.
            let old: Vec<u64> = b.tiles().filter_map(|t| Some(app.world().resource::<Works>().cell(t)?.id)).collect();
            for e in old.into_iter().filter_map(|id| entity(app.world(), id)).collect::<std::collections::BTreeSet<_>>() {
                app.world_mut().despawn(e);
            }
            Works::rebuild(app.world_mut());
            raise_piece(app.world_mut(), owner, b.kind, b.at, b.facing, b.level);
        }
    }
}

#[test]
fn it_hears_of_a_lord_who_fell_and_so_does_a_match_taken_up_at_that_moment() {
    let mut app = field(meadow(&[]), &[(hard(Persona::Raider), 0), (Control::Human, 1), (Control::Human, 2)]);
    run(&mut app, 200);
    let rivals = |app: &App| mind(app, 1).wits.rivals.iter().map(|r| r.player).collect::<Vec<_>>();
    assert_eq!(rivals(&app), [2, 3]);
    get_mut::<Cause>(app.world_mut(), 3).unwrap().left = 0;
    while get::<Realm>(app.world(), 3).unwrap().fallen_at.is_none() {
        run(&mut app, 1);
    }
    let mut again = reloaded(&mut app);
    for app in [&mut app, &mut again] {
        run(app, 1);
        assert_eq!(rivals(app), [2]);
        run(app, 300);
    }
    assert_eq!(app.world().resource::<StateHash>().0, again.world().resource::<StateHash>().0);
}

#[test]
fn two_machines_and_a_loaded_save_think_the_same() {
    let who = [(hard(Persona::Raider), 0), (hard(Persona::Zealot), 1), (Control::Bot { difficulty: Difficulty::Easy, persona: Persona::Steward }, 0)];
    let mut both = [0, 1].map(|_| field(meadow(&[(50, 50, 8, 4, '=')]), &who));
    for app in &mut both {
        army(app, 1, CompanyKind::Turcopoles, 2, 30, 30);
        army(app, 1, CompanyKind::Sergeants, 3, 36, 30);
        army(app, 2, CompanyKind::SpearGuard, 4, 76, 78);
    }
    let mut changed = 0;
    let mut third: Option<App> = None;
    for tick in 0..2400u64 {
        both.iter_mut().for_each(|a| step(a.world_mut()));
        let now = both[0].world().resource::<StateHash>().0;
        let [a, b] = &mut both;
        assert!(now == b.world().resource::<StateHash>().0, "apart at {tick}: {:?}", apart(a, b));
        if let Some(c) = &mut third {
            step(c.world_mut());
            assert!(now == c.world().resource::<StateHash>().0, "the loaded match left at {tick}: {:?}", apart(a, c));
        }
        if tick == 1150 {
            third = Some(reloaded(&mut both[0]));
        }
        changed += u32::from(!both[0].world().resource::<BotOrders>().0.is_empty());
    }
    assert!(changed > 20, "the bots hardly did anything: {changed}");
    assert!(mind(&both[0], 1).journal.len() > 1, "{}", told(&both[0], 1));
}

fn reloaded(of: &mut App) -> App {
    let bytes = save(of.world_mut());
    let map = of.world().resource::<Map>().0.clone();
    let mut c = App::new();
    c.add_plugins(SimPlugin);
    c.insert_resource(Map(map.clone()));
    Loaded::read(&bytes).unwrap().restore(c.world_mut(), map).unwrap();
    c
}

/// A player may come back on any tick, also between two turns of a town.
#[test]
fn a_match_may_be_taken_up_on_any_tick() {
    let bot = |persona, team| (hard(persona), team);
    let who = [bot(Persona::Steward, 0), bot(Persona::Zealot, 1), bot(Persona::Raider, 0), bot(Persona::Steward, 1)];
    let mut a = field(GameMap::generate(MapSpec { seed: 8, theatre: Theatre::Outremer, players: 4 }), &who);
    let mut b = reloaded(&mut a);
    for tick in 1..1200u64 {
        step(a.world_mut());
        step(b.world_mut());
        let now = a.world().resource::<StateHash>().0;
        assert!(now == b.world().resource::<StateHash>().0, "apart at {tick}: {:?}", apart(&mut a, &mut b));
        if tick % 7 == 0 {
            b = reloaded(&mut a);
        }
    }
}

fn apart(a: &mut App, b: &mut App) -> Vec<String> {
    let (x, y) = (digests(a.world_mut()), digests(b.world_mut()));
    x.iter().zip(&y).filter(|(p, q)| p != q).map(|(p, _)| p.0.to_string()).collect()
}

#[test]
fn it_ships_its_host_over_the_strait_and_lands_it_together() {
    let mut app = field(meadow(&[(0, 50, SIDE, 14, '~')]), &[(hard(Persona::Zealot), 0), (Control::Human, 1)]);
    let host = army(&mut app, 1, CompanyKind::Sergeants, 7, 20, 26);
    for x in [14, 20, 26] {
        raise_company(app.world_mut(), 1, CompanyKind::Barge, 1, t(x, 54).centre(), 0);
    }
    look_at_castle(&mut app);
    let over = |a: &App, id: u64| at(a, id).is_some_and(|p| p.y > 64);
    let landed = within(&mut app, 300, |a| {
        // Nobody goes for the castle while friends are still on the other side.
        let across = host.iter().filter(|&&c| over(a, c)).count();
        let ahead = host.iter().filter_map(|&c| at(a, c)).any(|p| dist(p, t(95, 95).centre()) < 24);
        assert!(!ahead || across == host.len(), "{across} went on alone: {}", told(a, 1));
        across == host.len()
    });
    assert!(landed.is_some(), "{}", told(&app, 1));
}

#[test]
fn it_keeps_its_transports_in_while_warships_hold_the_strait() {
    let mut app = field(meadow(&[(0, 50, SIDE, 14, '~')]), &[(hard(Persona::Zealot), 0), (Control::Human, 1)]);
    let host = army(&mut app, 1, CompanyKind::Sergeants, 7, 20, 26);
    for x in [14, 20, 26] {
        raise_company(app.world_mut(), 1, CompanyKind::Barge, 1, t(x, 54).centre(), 0);
    }
    let galleys: Vec<u64> = [54, 57, 60].map(|y| raise_company(app.world_mut(), 2, CompanyKind::Galley, 1, t(37, y).centre(), 0)).into();
    look_at_castle(&mut app);
    let over = |a: &App, id: u64| at(a, id).is_some_and(|p| p.y > 64);
    let sailed = within(&mut app, 90, |a| host.iter().any(|&c| over(a, c) || get::<Orders>(a.world(), c).is_some_and(|o| o.now.task == Task::Occupy)));
    assert_eq!(sailed, None, "{}", told(&app, 1));
    let gone = Intent::to(Task::March, t(110, 57).centre());
    push(&mut app, 2, C::Order { companies: galleys, intent: gone, queued: false });
    let landed = within(&mut app, 500, |a| host.iter().any(|&c| over(a, c)));
    assert!(landed.is_some(), "nobody came once they were gone: {}", told(&app, 1));
}

#[test]
fn it_looks_at_the_walls_of_a_castle_that_is_not_the_nearest() {
    let mut app = field(meadow(&[]), &[(hard(Persona::Besieger), 0), (Control::Human, 1), (Control::Human, 2)]);
    army(&mut app, 1, CompanyKind::Sergeants, 7, 60, 60);
    company(&mut app, 1, CompanyKind::Ram, 56, 60);
    army(&mut app, 3, CompanyKind::Sergeants, 9, 24, 80);
    wall_in(&mut app, 11, t(84, 94), 1);
    look_at_castle(&mut app);
    let blows = |a: &App| mind(a, 1).plan.as_ref().is_some_and(|p| p.goal == Goal::Besiege && p.steps.iter().any(|s| matches!(s.step, Step::Breach { .. })));
    let seen = within(&mut app, 60, |a| blows(a));
    assert!(seen.is_some(), "{}", told(&app, 1));
}

#[test]
fn it_camps_out_of_bowshot_and_not_behind_an_open_gate() {
    let hills = meadow(&[(68, 68, 23, 44, '^'), (68, 68, 44, 23, '^')]);
    let mut app = field(hills, &[(hard(Persona::Besieger), 0), (Control::Human, 1)]);
    army(&mut app, 1, CompanyKind::Sergeants, 7, 40, 88);
    company(&mut app, 1, CompanyKind::Ram, 36, 88);
    let gate = wall_in(&mut app, 15, t(80, 94), 1);
    push(&mut app, 2, C::SetGate { building: gate, stance: GateStance::Open });
    look_at_castle(&mut app);
    let camp = |a: &App| {
        let p = mind(a, 1).plan.as_ref().filter(|p| p.goal == Goal::Besiege)?;
        p.steps.iter().find_map(|s| if let Step::Move { to } = s.step { Some(to) } else { None })
    };
    assert!(within(&mut app, 60, |a| camp(a).is_some()).is_some(), "{}", told(&app, 1));
    let at = camp(&app).unwrap();
    let out = (at.tx - 95).abs().max((at.ty - 95).abs()) - 15;
    assert!(Fx::from_num(out) + Fx::ONE >= company_def(CompanyKind::Archers).range, "it camps at {at:?}");
}

#[test]
fn a_scout_who_thirsts_drinks_and_a_ram_is_never_one() {
    // The pond lies behind a cliff, so he is near it long before he can drink.
    let desert = || meadow(&[(34, 0, 60, 60, 'd'), (76, 8, 1, 26, '#'), (81, 20, 3, 3, '=')]);
    let scouts = |a: &App, id: u64| mind(a, 1).wits.duties.iter().any(|d| d.company == id && d.post == mind::Post::Scout);
    let mut app = field(desert(), &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    let ram = company(&mut app, 1, CompanyKind::Ram, 20, 24);
    assert_eq!(within(&mut app, 30, |a| scouts(a, ram)), None, "a ram was sent to look round");

    let mut app = field(desert(), &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    let scout = raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 3, t(70, 21).centre(), 0);
    assert!(within(&mut app, 30, |a| scouts(a, scout)).is_some(), "{}", told(&app, 1));
    get_mut::<Supply>(app.world_mut(), scout).unwrap().thirst = fx!("100");
    let drank = within(&mut app, 60, |a| get::<Supply>(a.world(), scout).is_some_and(|s| s.thirst < 60));
    assert!(drank.is_some(), "{:?} at {:?}", mind(&app, 1).wits.duties, at(&app, scout));
}

#[test]
fn a_scout_driven_home_stays_there_while_the_enemy_is_at_the_door() {
    let mut app = against(hard(Persona::Steward));
    let scout = raise_company(app.world_mut(), 1, CompanyKind::Turcopoles, 3, t(22, 17).centre(), 0);
    let foe = company(&mut app, 2, CompanyKind::Mamluks, 30, 17);
    run(&mut app, 10 * SECOND);
    let (mut last, mut told) = (0, 0);
    for _ in 0..30 * SECOND {
        run(&mut app, 1);
        assert!(at(&app, scout).is_some() && at(&app, foe).is_some(), "they came to blows");
        let issued = order(&app, scout).issued;
        told += u32::from(issued != last);
        last = issued;
    }
    assert!(told <= 4, "{told} orders in half a minute: {:?}", mind(&app, 1).wits.duties);
}

#[test]
fn a_company_near_a_fight_has_one_master() {
    let mut app = against(hard(Persona::Steward));
    // The nearer sees the enemy off, the other stands behind and out of his reach.
    let near = company(&mut app, 1, CompanyKind::SpearGuard, 30, 30);
    let behind = company(&mut app, 1, CompanyKind::SpearGuard, 26, 17);
    army(&mut app, 2, CompanyKind::Mamluks, 2, 41, 40);
    run(&mut app, 5 * SECOND);
    let mut last = [near, behind].map(|c| order(&app, c).issued);
    let mut told = [0, 0];
    for _ in 0..30 * SECOND {
        run(&mut app, 1);
        for (n, c) in [near, behind].into_iter().enumerate().filter(|(_, c)| at(&app, *c).is_some()).collect::<Vec<_>>() {
            let issued = order(&app, c).issued;
            told[n] += u32::from(issued != last[n]);
            last[n] = issued;
        }
    }
    assert!(told.iter().all(|&n| n <= 8), "{told:?} orders in half a minute: {:?}", mind(&app, 1).wits.duties);
}

#[test]
fn a_host_that_musters_before_a_desert_town_goes_in_to_drink() {
    let map = meadow(&[(0, 0, SIDE, SIDE, 'd')]);
    let mut app = field(map, &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    let host = army(&mut app, 1, CompanyKind::Sergeants, 3, 38, 14);
    let muster = Plan {
        goal: Goal::Besiege,
        method: Method::Direct,
        subject: 0,
        against: 2,
        spot: mind::Spot::Seat,
        place: t(95, 95),
        reason: Reason::Growing,
        doubts: Vec::new(),
        steps: vec![PlannedStep { step: Step::Muster { at: t(40, 16), strength: 9 }, test: Test::Elapsed, patience: 100_000 }],
        at: 0,
        made: 0,
        since: 0,
        hope: 50,
        worth: Fx::ZERO,
    };
    let mut worst = Fx::ZERO;
    for _ in 0..240 {
        get_mut::<Mind>(app.world_mut(), 1).unwrap().plan = Some(muster.clone());
        run(&mut app, SECOND);
        worst = host.iter().filter_map(|&c| get::<Supply>(app.world(), c)).map(|s| s.thirst).fold(worst, Fx::max);
    }
    assert!(worst > 20, "the country was not dry, or nobody mustered: {worst}");
    assert!(worst < 75, "thirst rose to {worst} with a well at hand");
}

#[test]
fn a_large_host_all_drinks_at_one_small_pool() {
    let map = meadow(&[(0, 0, SIDE, SIDE, 'd'), (55, 55, 2, 2, '=')]);
    let mut app = field(map, &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    let host = army(&mut app, 1, CompanyKind::Turcopoles, 9, 36, 40);
    for &c in &host {
        get_mut::<Supply>(app.world_mut(), c).unwrap().thirst = fx!("80");
    }
    let drink = Plan {
        goal: Goal::Besiege,
        method: Method::Direct,
        subject: 0,
        against: 2,
        spot: mind::Spot::Seat,
        place: t(95, 95),
        reason: Reason::Growing,
        doubts: Vec::new(),
        steps: vec![PlannedStep { step: Step::Drink { at: t(52, 53) }, test: Test::Elapsed, patience: 100_000 }],
        at: 0,
        made: 0,
        since: 0,
        hope: 50,
        worth: Fx::ZERO,
    };
    let mut best = vec![Fx::MAX; host.len()];
    for _ in 0..60 {
        get_mut::<Mind>(app.world_mut(), 1).unwrap().plan = Some(drink.clone());
        run(&mut app, SECOND);
        for (least, &c) in best.iter_mut().zip(&host) {
            *least = get::<Supply>(app.world(), c).map_or(Fx::ZERO, |s| s.thirst).min(*least);
        }
    }
    assert!(best.iter().all(|&t| t < 15), "somebody never drank: {best:?}");
}

#[test]
fn it_goes_past_the_yards_and_storms_the_keep() {
    let mut app = against(hard(Persona::Zealot));
    let yard = raise_piece(app.world_mut(), 2, BuildingKind::Barracks, t(82, 100), 0, 1);
    army(&mut app, 1, CompanyKind::Sergeants, 8, 74, 80);
    look_at_castle(&mut app);
    let keep = {
        let w = app.world_mut();
        w.query::<(&GameId, &Owner, &Building)>().iter(w).find(|(_, o, b)| o.0 == 2 && b.kind == BuildingKind::Keep).unwrap().0.0
    };
    let taken = within(&mut app, 180, |a| get::<Owner>(a.world(), keep) == Some(&Owner(1)));
    assert!(taken.is_some(), "{}", told(&app, 1));
    assert!(get::<Building>(app.world(), yard).is_some_and(Building::standing), "they stopped to pull down a barracks");
}

#[test]
fn it_does_not_run_after_a_patrol() {
    let mut app = against(hard(Persona::Zealot));
    let host = army(&mut app, 1, CompanyKind::Sergeants, 4, 24, 24);
    let riders = raise_company(app.world_mut(), 2, CompanyKind::Turkmens, 2, t(38, 36).centre(), 0);
    for n in 0..40 {
        // They show themselves at one side and then at the other.
        let to = if n / 10 % 2 == 0 { t(60, 30) } else { t(30, 60) };
        push(&mut app, 2, C::Order { companies: vec![riders], intent: Intent::to(Task::March, to.centre()), queued: false });
        run(&mut app, SECOND);
        let chasing = host.iter().filter(|&&c| order(&app, c).task == Task::Attack && order(&app, c).subject == riders).count();
        assert!(chasing <= 1, "{chasing} companies chase two riders: {}", told(&app, 1));
    }
}

#[test]
fn a_bell_that_calls_people_in_does_not_ring_for_ever() {
    let mut app = against(hard(Persona::Steward));
    for i in 0..12 {
        spawn_settler(app.world_mut(), 1, t(12 + i % 6, 24 + i / 6).centre());
    }
    let foes = army(&mut app, 2, CompanyKind::SpearGuard, 3, 34, 34);
    push(&mut app, 2, C::Order { companies: foes, intent: Intent::to(Task::Hold, t(34, 34).centre()), queued: false });
    let mut shut = 0;
    for _ in 0..150 {
        run(&mut app, SECOND);
        shut += u64::from(get::<Policy>(app.world(), 1).unwrap().alarm);
    }
    assert!(shut < 90, "nobody worked for {shut} of 150 seconds: {}", told(&app, 1));
}

#[test]
fn it_goes_out_by_the_sally_port_at_the_engines_and_comes_home() {
    let mut app = against(hard(Persona::Steward));
    for n in 0..=28 {
        raise_piece(app.world_mut(), 1, BuildingKind::Wall, t(28, n), 0, 1);
        if n < 28 {
            raise_piece(app.world_mut(), 1, BuildingKind::Wall, t(n, 28), 0, 1);
        }
    }
    let port = raise_piece(app.world_mut(), 1, BuildingKind::Postern, t(40, 26), 0, 1);
    army(&mut app, 1, CompanyKind::Sergeants, 2, 14, 12);
    army(&mut app, 2, CompanyKind::Mamluks, 6, 38, 8);
    let engine = company(&mut app, 2, CompanyKind::Mangonel, 42, 22);
    let out = |a: &mut App| companies(a, 1).iter().any(|&c| at(a, c).is_some_and(|p| dist(p, t(42, 22).centre()) < 8));
    assert!(within(&mut app, 90, out).is_some(), "nobody went out: {:?}", mind(&app, 1).wits.duties);
    let gone = |a: &mut App| at(a, engine).is_none();
    assert!(within(&mut app, 60, gone).is_some(), "the engine still stands");
    let home = |a: &mut App| companies(a, 1).iter().all(|&c| at(a, c).is_none_or(|p| p.x < 28));
    assert!(within(&mut app, 90, home).is_some(), "they never came home: {:?}", mind(&app, 1).wits.duties);
    assert!(get::<Building>(app.world(), port).is_some());
}

#[test]
fn it_gives_up_a_site_nobody_can_walk_to() {
    let map = meadow(&[(30, 12, 8, 8, '#'), (31, 13, 6, 6, '.')]);
    let mut app = field(map, &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    push(&mut app, 1, C::Build { kind: BuildingKind::House, at: t(33, 15), facing: 0 });
    run(&mut app, 2);
    let there = |app: &mut App| app.world().resource::<Works>().plan(1, t(33, 15)).is_some();
    assert!(there(&mut app));
    assert!(within(&mut app, 60, |app| !there(app)).is_some());
}

#[test]
fn it_weighs_the_city_though_a_dozen_places_of_its_own_lie_nearer() {
    let mut wells: Vec<(i32, i32, i32, i32, char)> = (0..12).map(|n| (6 + n % 4 * 8, 34 + n / 4 * 6, 1, 1, 'W')).collect();
    wells.push((60, 60, 1, 1, 'C'));
    let mut app = field(meadow(&wells), &[(hard(Persona::Steward), 0), (Control::Human, 1)]);
    let w = app.world_mut();
    let own: Vec<_> = w.query::<(bevy_ecs::entity::Entity, &Site)>().iter(w).filter(|s| s.1.kind == SiteKind::Well).map(|s| s.0).collect();
    assert_eq!(own.len(), 12);
    for e in own {
        w.entity_mut(e).insert(Owner(1));
    }
    w.resource_mut::<Tick>().0 = 600 * SECOND;
    army(&mut app, 1, CompanyKind::Sergeants, 6, 24, 24);
    assert!(within(&mut app, 60, |app| {
        mind(app, 1).plan.as_ref().is_some_and(|p| p.goal == Goal::Claim && p.place == t(60, 60))
    }).is_some());
}

#[test]
fn it_builds_and_musters_on_round_its_camp_when_its_keep_has_fallen() {
    let mut app = against(hard(Persona::Steward));
    raise_piece(app.world_mut(), 1, BuildingKind::Camp, t(30, 14), 0, 1);
    raise_piece(app.world_mut(), 1, BuildingKind::Store, t(30, 22), 0, 1);
    raise_piece(app.world_mut(), 1, BuildingKind::Barracks, t(38, 14), 0, 1);
    raise_piece(app.world_mut(), 1, BuildingKind::House, t(38, 22), 0, 1);
    let keep = commands::home_keep(app.world(), 1).unwrap().0;
    commands::raze(app.world_mut(), keep);
    for id in companies(&mut app, 1) {
        commands::men_of(app.world(), id).into_iter().for_each(|(man, _)| despawn(app.world_mut(), man));
        despawn(app.world_mut(), id);
    }
    run(&mut app, SECOND);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 =
        Goods::of(&[(Good::Wood, 400), (Good::Stone, 300), (Good::Food, 400), (Good::Gold, 300), (Good::Arms, 100)]);
    let mine = |a: &mut App| {
        let w = a.world_mut();
        w.query::<(&Owner, &Building)>().iter(w).filter(|(o, _)| o.0 == 1).count()
    };
    let before = mine(&mut app);
    assert!(within(&mut app, 60, |a| mine(a) > before).is_some(), "nothing is built: {}", told(&app, 1));
    assert!(within(&mut app, 120, |a| !companies(a, 1).is_empty()).is_some(), "nobody is called up: {}", told(&app, 1));
}

/// A wall stands about the Keep of player 1 and shuts off the only wood, which
/// lies in a dell that opens on nothing but the town.
#[test]
fn it_opens_its_wall_to_the_wood_the_wall_shut_off() {
    let dell = [(18, 0, 31, 8, '#'), (18, 25, 31, 9, '#'), (48, 8, 1, 17, '#'), (42, 10, 2, 12, 'T')];
    let map = meadow(&dell);
    let keep = t(16, 16);
    let plot = |t: Tile| match map.contains(t) && map.passable(Domain::Land, t) {
        true if map.nodes().iter().any(|n| Tile::under(n.pos) == t) => Plot::Bad,
        true => Plot::Free,
        false => Plot::Shut,
    };
    let ring = castle::ring(keep, (9, 11, 12), &[0; castle::RAYS], plot).unwrap();
    // One gate, on the far side from the wood.
    let mut line = (0..4).map(|front| castle::gated(keep, front, ring.clone(), plot)).find(|l| l.gates[0].1.tx < keep.tx - 6).unwrap();
    line.gates.truncate(1);
    let works = castle::works(keep, &line, plot);
    let mut app = field(map, &[(hard(Persona::Raider), 0), (Control::Human, 1)]);
    let w = app.world_mut();
    for p in works.gates.iter().chain(&works.towers) {
        raise_piece(w, 1, p.kind, p.at, p.facing, 1);
    }
    for &at in &works.bricks {
        raise_piece(w, 1, BuildingKind::Wall, at, 0, 1);
    }
    let town = &mut get_mut::<Mind>(w, 1).unwrap().wits.town;
    (town.laid, town.keep, town.drawn, town.line) = (true, Some(keep), 1, line);
    let wood = |app: &mut App| -> i32 { app.world_mut().query::<&Node>().iter(app.world()).filter(|n| n.kind == NodeKind::Timber).map(|n| n.left).sum() };
    let before = wood(&mut app);
    let felled = within(&mut app, 1200, |app| {
        get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Wood, 150), (Good::Stone, 300), (Good::Gold, 200), (Good::Food, 200)]);
        wood(app) < before
    });
    let gates = app.world_mut().query::<&Building>().iter(app.world()).filter(|b| b.kind == BuildingKind::Gatehouse).map(|b| b.at).collect::<Vec<_>>();
    assert!(felled.is_some(), "nobody got to the wood, gates {gates:?}: {}", told(&app, 1));
    assert_eq!(gates.len(), 2, "{gates:?}");
}
