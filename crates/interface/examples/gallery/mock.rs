//! One war, set by hand out of the sim's own rows, for the interface to show.

use bevy::prelude::*;
use saladin_bridge::{Groups, LocalPlayer, Sighted};
use saladin_interface::state::Happened;
use saladin_protocol::setup::{raise_company, raise_piece, spawn_settler};
use saladin_protocol::systems::known;
use saladin_protocol::Event;
use saladin_protocol::*;
use saladin_sim::fx;
use saladin_sim::mind::{Goal, Method, Plan, PlannedStep, Reason, Spot, Step, Test, Thought, Turn};
use saladin_sim::{
    BuildState, BuildingKind, Calling, Choice, CompanyKind, Difficulty, Drill, Faction, Fx, Good, Goods, Grant, MapSpec,
    Moment, NodeKind, Order, Persona, Ration, Rules, Shape, SiteKind, Standard, Task, Tax, Theatre, Tile, Trait, V2, Wait,
};

pub const ME: u64 = 1;
pub const ALLY: u64 = 2;
pub const FOE: u64 = 3;
pub const FOE_TWO: u64 = 4;
/// Minute 14 and a little.
pub const NOW: u64 = 17_260;

fn bot(player: u64, name: &str, faction: Faction, team: u8, persona: Persona) -> SeatSetup {
    SeatSetup { player, name: name.into(), faction, team, control: Control::Bot { difficulty: Difficulty::Normal, persona } }
}

pub fn setup(faction: Faction, players: usize) -> MatchSetup {
    let other = if faction == Faction::Ayyubid { Faction::Crusader } else { Faction::Ayyubid };
    let names = |f| if f == Faction::Ayyubid { ["Al-Adil", "Gokbori", "Al-Afdal", "Taqi al-Din"] } else { ["Raymond", "Conrad", "Gerard", "Reynald"] };
    let mut seats = vec![SeatSetup { player: ME, name: "Salama".into(), faction, team: 0, control: Control::Human }];
    let personas = [Persona::Steward, Persona::Besieger, Persona::Raider, Persona::Zealot];
    for i in 1..players {
        let mine = i < players / 2;
        let f = if mine { faction } else { other };
        seats.push(bot(i as u64 + 1, names(f)[i % 4], f, u8::from(!mine), personas[i % 4]));
    }
    MatchSetup { map: MapSpec { seed: 11, theatre: Theatre::Outremer, players: players as u8 }, rules: Rules::ALL, seats }
}

/// Seat everyone on real ground.
pub fn begin(world: &mut World, setup: MatchSetup) {
    world.resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup)));
    step(world);
    assert_eq!(world.resource::<Match>().phase, Phase::Running, "the match began");
}

pub fn entity(world: &World, id: u64) -> Entity {
    world.resource::<GameIndex>().get(id).expect("this row stands")
}

pub fn edit<C: Component<Mutability = bevy::ecs::component::Mutable>>(world: &mut World, id: u64, f: impl FnOnce(&mut C)) {
    let e = entity(world, id);
    f(&mut world.get_mut::<C>(e).expect("this row has it"));
}

fn home(world: &World) -> Tile {
    world.resource::<Map>().seats()[0].keep
}

/// The nearest free ground to a wish.
fn spot(world: &World, wish: Tile, size: (i32, i32)) -> Tile {
    let map = world.resource::<Map>();
    let works = world.resource::<Works>();
    let fits = |t: Tile| (0..size.0).all(|x| (0..size.1).all(|y| map.buildable(t.step(x, y)) && works.cell(t.step(x, y)).is_none()));
    (0..14)
        .flat_map(|r: i32| (-r..=r).flat_map(move |x| [(x, -r), (x, r), (-r, x), (r, x)]))
        .map(|(x, y)| wish.step(x, y))
        .find(|t| fits(*t))
        .unwrap_or(wish)
}

fn put(world: &mut World, player: u64, kind: BuildingKind, at: Tile) -> u64 {
    let def = saladin_sim::structure_def(kind);
    let at = spot(world, at, def.size);
    raise_piece(world, player, kind, at, 0, 1)
}

fn company(world: &mut World, player: u64, kind: CompanyKind, at: Tile, men: usize) -> u64 {
    let size = saladin_sim::company_def(kind).men;
    let id = raise_company(world, player, kind, men.min(usize::from(size)), at.centre(), 0);
    edit::<Company>(world, id, |c| c.size = size);
    id
}

fn stand(world: &mut World, id: u64, task: Task, shape: Shape) {
    edit::<Orders>(world, id, |o| {
        let mut now: Order = o.now;
        (now.task, now.shape) = (task, shape);
        o.now = now;
    });
}

pub struct Cast {
    pub barracks: u64,
    pub smithy: u64,
    pub market: u64,
    pub gate: u64,
    pub site: u64,
    pub great: u64,
    pub companies: Vec<u64>,
    pub village: u64,
    pub city: u64,
}

#[derive(Resource)]
pub struct Troupe(pub Cast);

/// A town in its fourteenth minute, an army half at home and half in trouble.
pub fn stage(world: &mut World) {
    world.resource_mut::<Tick>().0 = NOW;
    let keep = home(world);
    let mut own = |kind, x, y| put(world, ME, kind, keep.step(x, y));
    for (x, y) in [(6, -2), (6, 3), (9, 0), (-6, 4), (-8, 0)] {
        own(BuildingKind::House, x, y);
    }
    own(BuildingKind::Store, 3, 7);
    own(BuildingKind::Farm, -3, 9);
    own(BuildingKind::Farm, -9, 9);
    own(BuildingKind::Mill, 2, 12);
    own(BuildingKind::Bakery, 7, 9);
    own(BuildingKind::Shrine, -4, -7);
    own(BuildingKind::Well, 7, 1);
    let great = own(BuildingKind::GreatWork, -14, 3);
    let market = own(BuildingKind::Market, 4, -8);
    let smithy = own(BuildingKind::Smithy, 11, 5);
    let barracks = own(BuildingKind::Barracks, 11, -6);
    own(BuildingKind::Stable, 16, 0);
    let gate = own(BuildingKind::Gatehouse, 0, -14);
    let site = own(BuildingKind::Tower, 6, -14);
    for x in -9..-1 {
        own(BuildingKind::Wall, x, -14);
    }
    let mine = keep_of(world, ME);
    edit::<Building>(world, mine, |b| b.level = 2);
    edit::<Workshop>(world, smithy, |w| {
        w.input = Goods::of(&[(Good::Iron, 1), (Good::Wood, 6)]);
        (w.output, w.progress) = (4, fx!("5"));
    });
    edit::<Yard>(world, barracks, |y| {
        y.queue = vec![
            Muster { done: fx!("14"), out: 9, ..Muster::new(CompanyKind::SpearGuard, Goods::NONE) },
            Muster::new(CompanyKind::Archers, Goods::NONE),
            Muster::new(CompanyKind::Archers, Goods::NONE),
        ];
    });
    let e = entity(world, site);
    let mut b = *world.get::<Building>(e).expect("a tower");
    b.state = BuildState::Rising;
    edit::<Health>(world, site, |h| h.hp = h.max * 22 / 60);
    world.entity_mut(e).insert((b, Raising { done: fx!("22"), paid: Goods::of(&[(Good::Stone, 30)]), batch: site, turn: 0 }));

    for i in 0..19 {
        let at = keep.step(4 + i % 5, 5 + i / 5).centre();
        spawn_settler(world, ME, at);
    }
    let everybody: Vec<Entity> = {
        let mut q = world.query_filtered::<(Entity, &GameId, &Owner), With<Settler>>();
        let mut v: Vec<(u64, Entity)> = q.iter(world).filter(|(_, _, o)| o.0 == ME).map(|(e, id, _)| (id.0, e)).collect();
        v.sort();
        v.into_iter().map(|(_, e)| e).collect()
    };
    let work = [Calling::Farming; 9]
        .into_iter()
        .chain([Calling::Wood; 6])
        .chain([Calling::Rock; 2])
        .chain([Calling::Craft; 6])
        .chain([Calling::Building; 4]);
    for (i, (e, calling)) in everybody.into_iter().zip(work).enumerate() {
        let mut s = world.get_mut::<Settler>(e).expect("a settler");
        s.calling = calling;
        s.errand = Errand::Working;
        match i {
            15 | 16 => (s.errand, s.wait) = (Errand::Idle, Some(Wait::NoDeposit(NodeKind::Iron))),
            17 | 18 => s.work = smithy,
            23 | 24 => (s.errand, s.work) = (Errand::Working, site),
            26 => (s.errand, s.wait) = (Errand::Idle, Some(Wait::NoPlace)),
            _ => {}
        }
    }

    // Let the town take stock of itself. It moves nobody far in half a second.
    for _ in 0..10 {
        step(world);
    }
    world.resource_mut::<Tick>().0 = NOW;

    // The field.
    let map = world.resource::<Map>().clone();
    let sites = map.plan().sites.clone();
    let near = |kind: SiteKind, n: usize| {
        let mut all: Vec<Tile> = sites.iter().filter(|s| s.kind == kind).map(|s| s.at).collect();
        all.sort_by_key(|t| (t.tx - keep.tx).pow(2) + (t.ty - keep.ty).pow(2));
        all.get(n).copied()
    };
    let out = near(SiteKind::Village, 1).unwrap_or(keep);
    let first: Vec<u64> = {
        let mut q = world.query::<(&GameId, &Owner, &Company)>();
        q.iter(world).filter(|(_, o, _)| o.0 == ME).map(|(id, ..)| id.0).collect()
    };
    let mut men = first;
    let host: &[(CompanyKind, Tile, usize)] = &[
        (CompanyKind::SpearGuard, out.step(2, 2), 9),
        (CompanyKind::Archers, out.step(-3, 5), 14),
        (CompanyKind::Archers, out.step(3, 6), 11),
        (CompanyKind::Turkmens, out.step(8, -3), 7),
        (CompanyKind::Mamluks, keep.step(-4, -10), 10),
        (CompanyKind::Naffatun, keep.step(3, -11), 9),
        (CompanyKind::Mangonel, keep.step(-9, -9), 1),
    ];
    for &(kind, at, n) in host {
        men.push(company(world, ME, kind, at, n));
    }
    let set = |world: &mut World, i: usize, nerve: Fx, thirst: Fx, fed: Fx, strain: Fx| {
        edit::<Nerve>(world, men[i], |n| n.now = nerve);
        edit::<Supply>(world, men[i], |s| (s.thirst, s.fed, s.strain) = (thirst, fed, strain));
    };
    set(world, 1, fx!("31"), fx!("72"), fx!("0.6"), fx!("1.4"));
    set(world, 2, fx!("58"), fx!("64"), fx!("0.6"), fx!("1.4"));
    set(world, 3, fx!("77"), fx!("41"), fx!("0.6"), fx!("1.5"));
    set(world, 4, fx!("12"), fx!("20"), fx!("1"), fx!("0.8"));
    edit::<Nerve>(world, men[1], |n| n.last_blow = NOW - 20);
    edit::<Nerve>(world, men[4], |n| (n.broken, n.last_blow) = (true, NOW - 30));
    edit::<Company>(world, men[0], |c| (c.kills, c.honours, c.trait_) = (23, 2, Some(Trait::Steady)));
    edit::<Company>(world, men[1], |c| c.kills = 14);
    edit::<Company>(world, men[2], |c| (c.kills, c.honours) = (31, 1));
    edit::<Company>(world, men[5], |c| (c.kills, c.honours, c.trait_, c.standard) = (52, 3, Some(Trait::HardRiders), Standard::Preacher));
    stand(world, men[1], Task::Hold, Shape::Line);
    edit::<DrillState>(world, men[1], |d| (d.drill, d.until) = (Drill::Brace, u64::MAX));
    stand(world, men[2], Task::Attack, Shape::Line);
    stand(world, men[3], Task::Advance, Shape::Line);
    stand(world, men[5], Task::Guard, Shape::Wedge);
    stand(world, men[6], Task::Patrol, Shape::Column);
    let mut lords = world.query::<(&Owner, &mut Commander)>();
    for (o, mut c) in lords.iter_mut(world) {
        if o.0 == ME {
            c.with = men[5];
        }
    }
    for (i, kind) in [CompanyKind::Sergeants, CompanyKind::Sergeants, CompanyKind::Crossbows, CompanyKind::Knights].into_iter().enumerate() {
        company(world, FOE, kind, out.step(-12 + 7 * i as i32, -9), 20);
    }
    company(world, ALLY, CompanyKind::SpearGuard, out.step(20, 9), 20);
    company(world, ALLY, CompanyKind::Turkmens, out.step(26, 4), 14);

    // The war.
    let mut all: Vec<(u64, SiteKind, Tile)> = {
        let mut q = world.query::<(&GameId, &Site)>();
        q.iter(world).map(|(id, s)| (id.0, s.kind, s.at)).collect()
    };
    all.sort_by_key(|(_, _, t)| (t.tx - keep.tx).pow(2) + (t.ty - keep.ty).pow(2));
    let ids = |k: SiteKind| all.iter().filter(move |(_, kind, _)| *kind == k).map(|(id, ..)| *id).collect::<Vec<_>>();
    let (villages, wells, khans) = (ids(SiteKind::Village), ids(SiteKind::Well), ids(SiteKind::Khan));
    let city = ids(SiteKind::City)[0];
    let grants = [Grant::Demesne, Grant::Fief, Grant::Endowment, Grant::Demesne, Grant::Fief];
    for (i, id) in villages.iter().enumerate() {
        let owner = [ME, ME, ALLY, 0, FOE, ME, FOE, FOE_TWO, 0, FOE_TWO, ALLY, FOE][i % 12];
        own_site(world, *id, owner, grants[i % 5], i != 5);
    }
    for (i, id) in wells.iter().enumerate() {
        own_site(world, *id, [ME, 0, FOE, 0, ALLY][i % 5], Grant::Demesne, true);
    }
    for (i, id) in khans.iter().enumerate() {
        own_site(world, *id, [ME, FOE, 0][i % 3], Grant::Demesne, true);
    }
    own_site(world, city, FOE, Grant::Demesne, true);
    if let Some(id) = villages.get(3) {
        edit::<Site>(world, *id, |s| (s.claimant, s.claim) = (ME, fx!("0.62")));
    }
    // The ally's plan is about somewhere.
    let goal = khans.get(1).copied().unwrap_or(city);
    let made = |step| PlannedStep { step, test: Test::Arrived, patience: 400 };
    let at = out;
    let plan = Plan {
        goal: Goal::Raid,
        method: Method::Ambush,
        subject: goal,
        against: FOE,
        spot: Spot::Site(SiteKind::Khan),
        place: out,
        reason: Reason::Undefended { subject: goal, seen: NOW - 300 },
        doubts: Vec::new(),
        steps: vec![made(Step::Scout { at }), made(Step::Move { to: at }), made(Step::Hold { at }), made(Step::Withdraw)],
        at: 1,
        made: NOW - 260,
        since: NOW - 90,
        hope: 64,
        worth: Fx::ONE,
    };
    for (id, journal) in [(ALLY, &STEWARD[..]), (FOE, &BESIEGER), (FOE_TWO, &RAIDER)] {
        let journal = journal.iter().map(|&(s, goal, method, spot, turn, reason)| {
            let against = if matches!(spot, Spot::Seat | Spot::Field) { ME } else { 0 };
            Thought { tick: s * 20, goal, method, reason, turn, spot, place: out, against, hope: 60 }
        }).collect();
        edit::<Mind>(world, id, |m| (m.plan, m.journal) = (Some(plan.clone()), journal));
    }
    for (id, left) in [(ME, 6_120), (ALLY, 7_840), (FOE, 5_310), (FOE_TWO, 8_260)] {
        edit::<Cause>(world, id, |c| c.left = left);
    }
    edit::<Council>(world, ME, |c| c.made = vec![(Moment::KeepTwo, Choice::Second)]);
    let e = entity(world, ME);
    world.entity_mut(e).insert((
        Treasury(Goods::of(&[
            (Good::Wood, 312),
            (Good::Stone, 86),
            (Good::Iron, 4),
            (Good::Gold, 148),
            (Good::Grain, 41),
            (Good::Flour, 12),
            (Good::Food, 218),
            (Good::Arms, 9),
        ])),
        Policy { labour: [4, 3, 2, 2, 1], ration: Ration::Full, tax: Tax::Fair, alarm: false },
        Mood(58),
    ));

    see(world);
    let e = [men[1], men[2], men[3]];
    world.resource_mut::<Groups>().0[1] = e.to_vec();
    world.resource_mut::<Groups>().0[2] = vec![men[5], men[6]];
    world.insert_resource(LocalPlayer { id: ME, team: 0 });
    world.insert_resource(Troupe(Cast {
        barracks,
        smithy,
        market,
        gate,
        site, great,
        village: villages[0],
        city,
        companies: men,
    }));
}

pub fn keep_of(world: &mut World, player: u64) -> u64 {
    let mut q = world.query::<(&GameId, &Owner, &Building)>();
    q.iter(world).find(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep).map(|(id, ..)| id.0).expect("a keep")
}

/// Look around as the sim would, from everything my side has.
pub fn see(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let lie = saladin_sim::sight::Lie::of(&map);
    let mut eyes: Vec<V2> = Vec::new();
    let mut q = world.query::<(&Owner, &Body)>();
    eyes.extend(q.iter(world).filter(|(o, _)| o.0 == ME || o.0 == ALLY).map(|(_, b)| b.pos));
    let mut q = world.query::<(&Owner, &Building)>();
    eyes.extend(q.iter(world).filter(|(o, _)| o.0 == ME || o.0 == ALLY).map(|(_, b)| b.centre()));
    eyes.sort_by_key(|p| (p.x, p.y));
    let spotted: Vec<u64> = {
        let mut q = world.query::<(&GameId, &Owner, &Company)>();
        q.iter(world).filter(|(_, o, _)| o.0 == FOE).map(|(id, ..)| id.0).collect()
    };
    let mut vision = world.resource_mut::<Vision>();
    let sight = &mut vision.0[0];
    for p in eyes.iter().step_by(3) {
        sight.look(&lie, *p, fx!("46"), 0);
    }
    sight.close_eyes();
    for p in eyes.iter().step_by(3) {
        sight.look(&lie, *p, fx!("18"), 0);
    }
    sight.spotted = spotted;
    sight.spotted.sort_unstable();
    let known = known(world, 0);
    world.insert_resource(Sighted(known));
}

pub fn own_site(world: &mut World, id: u64, owner: u64, grant: Grant, linked: bool) {
    let e = entity(world, id);
    let mut site = *world.get::<Site>(e).expect("a site");
    (site.grant, site.linked) = (grant, linked);
    world.entity_mut(e).insert((site, Owner(owner)));
}

/// Something for the chronicle, a few of them already old.
pub fn news(world: &mut World) {
    let t = {
        let c = &world.resource::<Troupe>().0;
        (c.companies.clone(), c.village, c.city, c.smithy)
    };
    let tell = |world: &mut World, tick, event| {
        world.write_message(Happened { tick, event });
    };
    tell(world, 9_400, Event::SiteTaken { site: t.1, by: ME });
    tell(world, 11_000, Event::Gift { from: ALLY, to: ME, good: Good::Food, amount: 45 });
    tell(world, 14_020, Event::SiteTaken { site: t.2, by: FOE });
    tell(world, 16_700, Event::Finished { building: t.3 });
    tell(world, NOW - 60, Event::Signal { from: ALLY, at: Tile::new(120, 140).centre(), kind: SignalKind::Attack });
    tell(world, NOW - 20, Event::Broke { company: t.0[4] });
}

type Line = (u64, Goal, Method, Spot, Turn, Reason);

const VILLAGE: Spot = Spot::Site(SiteKind::Village);

const STEWARD: [Line; 3] = [
    (60, Goal::Settle, Method::Direct, Spot::Home, Turn::Began, Reason::Growing),
    (412, Goal::Claim, Method::Direct, VILLAGE, Turn::Began, Reason::Undefended { subject: 0, seen: 380 }),
    (790, Goal::Claim, Method::Direct, VILLAGE, Turn::Won, Reason::Riches),
];

const BESIEGER: [Line; 7] = [
    (40, Goal::Settle, Method::Direct, Spot::Home, Turn::Began, Reason::Growing),
    (260, Goal::Claim, Method::Direct, Spot::Site(SiteKind::City), Turn::Began, Reason::CityOpen),
    (455, Goal::Fortify, Method::Bastion, Spot::Home, Turn::Began, Reason::CameThisWayBefore { at: Tile::new(90, 90) }),
    (640, Goal::Meet, Method::Flank, Spot::Field, Turn::Began, Reason::Divided { near: 3, far: 4 }),
    (702, Goal::Meet, Method::Flank, Spot::Field, Turn::Won, Reason::Divided { near: 3, far: 4 }),
    (884, Goal::Recover, Method::Direct, Spot::Home, Turn::Began, Reason::Thirsty),
    (1190, Goal::Besiege, Method::FeintAndBreach, Spot::Seat, Turn::Began, Reason::WeakGate),
];

const RAIDER: [Line; 5] = [
    (52, Goal::Learn, Method::Direct, VILLAGE, Turn::Began, Reason::BlindSince { at: Tile::new(90, 90), tick: 0 }),
    (333, Goal::Raid, Method::Direct, Spot::Site(SiteKind::Khan), Turn::Began, Reason::Away { secs: 130 }),
    (610, Goal::Meet, Method::Ambush, Spot::Ford, Turn::Began, Reason::CameThisWayBefore { at: Tile::new(90, 90) }),
    (905, Goal::Relieve, Method::Direct, Spot::Home, Turn::Began, Reason::AllyPressed { player: FOE }),
    (1240, Goal::Besiege, Method::Direct, Spot::Seat, Turn::Failed, Reason::TooStrong),
];
