//! Plays a town for ten minutes under four hands and prints it minute by
//! minute.
//!
//! town [play] [seed,seed,..] [theatre]   the comparison
//! TOWN_MINUTES=20 plays longer; TOWN_EVERY=5 prints every fifth minute; TOWN_DETAIL=1 lists every hold-up at the end.
//!
//! town sweep [seeds]                     looks for anybody stuck, on any ground
//! town cost [players]                    what a tick of it costs
//! town raid [seeds]                      horsemen among the fields, four times
//! town idle [seed,seed,..] [theatre]     who stands about in the towns of three Hard bots, and why

mod plan;

use bevy_ecs::prelude::*;
use plan::*;
use saladin_protocol::*;
use saladin_sim::*;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Default, Clone, Copy)]
struct Minute {
    people: i32,
    beds: i32,
    mood: i32,
    made: Goods,
    stock: Goods,
    built: u32,
    soldiers: u32,
    resting: f64,
}

fn play(map: &Arc<GameMap>, layout: Layout, minutes: u64) -> (Vec<Minute>, Watch, usize) {
    let mut app = begin(map.clone(), 1);
    let mut steward = Steward::new(1, layout);
    let mut watch = Watch::default();
    let mut out = Vec::new();
    let mut made = Goods::NONE;
    let mut last = get::<Treasury>(app.world(), 1).unwrap().0;
    let mut rest = (0u64, 0u64);
    for t in 1..=minutes * 60 * TICKS_PER_SECOND {
        let w = app.world_mut();
        steward.think(w);
        let before = get::<Prices>(w, 1).unwrap().0;
        step(w);
        let now = get::<Treasury>(w, 1).unwrap().0;
        for g in Good::ALL.iter().copied() {
            // What a sale brings in was not made here.
            let sold = g == Good::Gold && sells(&before, &get::<Prices>(w, 1).unwrap().0);
            made.add(g, if sold { 0 } else { (now.get(g) - last.get(g)).max(0) });
        }
        last = now;
        if w.resource::<Tick>().0 % 4 == 1 {
            watch.look(w);
        }
        if t % (60 * TICKS_PER_SECOND) == 0 {
            let l = systems::ledger(w, 1);
            let tally = *get::<Tally>(w, 1).unwrap();
            let total: u64 = watch.resting.values().sum();
            let part = (total - rest.0) as f64 / (watch.looks - rest.1).max(1) as f64;
            rest = (total, watch.looks);
            out.push(Minute {
                people: l.people,
                beds: l.beds,
                mood: get::<Mood>(w, 1).unwrap().0,
                made,
                stock: now,
                built: tally.built,
                soldiers: tally.raised,
                resting: part * 100.0,
            });
        }
    }
    let broken = invariants::check(app.world());
    assert!(broken.is_empty(), "{broken:?}");
    if std::env::var("TOWN_DETAIL").is_ok() {
        detail(app.world_mut());
    }
    (out, watch, steward.refused)
}

fn detail(w: &mut World) {
    let l = systems::ledger(w, 1);
    println!("    callings {:?} resting {:?}", l.callings, l.resting.iter().map(|r| r.1.to_string()).collect::<Vec<_>>());
    for (id, why) in &l.held_up {
        println!("    {:?} {id}: {why}", get::<Building>(w, *id).unwrap().kind);
    }
    for (id, b, s) in w.query::<(&GameId, &Building, &Workshop)>().iter(w) {
        println!("    {:?} {} at {:?}: {s:?}", b.kind, id.0, b.at);
    }
}

fn row(name: &str, m: usize, s: &Minute) {
    let g = |x: Good| s.made.get(x);
    println!(
        "{name:>6} {:>3} | {:>3}/{:<3} {:>4} | {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} | {:>4} {:>4} | {:>4.1}%",
        m + 1, s.people, s.beds, s.mood, g(Good::Food), g(Good::Grain), g(Good::Flour), g(Good::Wood), g(Good::Stone), g(Good::Iron),
        g(Good::Arms), s.stock.get(Good::Food), s.stock.get(Good::Wood), s.stock.get(Good::Gold), s.built, s.soldiers, s.resting,
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "sweep") {
        return sweep(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(48));
    }
    if args.first().is_some_and(|a| a == "raid") {
        return raid(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(12));
    }
    if args.first().is_some_and(|a| a == "idle") {
        return idle(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "cost") {
        return cost(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(8));
    }
    let args = &args[usize::from(args.first().is_some_and(|a| a == "play"))..];
    let seeds: Vec<u64> = args.first().map_or(vec![1, 2, 3], |a| a.split(',').filter_map(|s| s.parse().ok()).collect());
    let theatre = args.get(1).and_then(|n| Theatre::ALL.iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(n))).copied().unwrap_or_default();
    println!("       min |  people mood |  made: food grain flour  wood stone  iron  arms | stock: food wood gold | built men | resting");
    let minutes = std::env::var("TOWN_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(10);
    let step = std::env::var("TOWN_EVERY").ok().and_then(|m| m.parse().ok()).unwrap_or(1).max(1);
    let mut sums = [const { Vec::<i64>::new() }; 4];
    sums.iter_mut().for_each(|s| s.resize(minutes as usize, 0));
    type Played = [(Vec<Minute>, Watch, usize); 4];
    let runs: Vec<Played> = seeds
        .chunks(6)
        .flat_map(|lot| {
            std::thread::scope(|s| {
                let play = |&seed| s.spawn(move || {
                    let map = Arc::new(GameMap::generate(MapSpec { seed, theatre, players: 1 }));
                    ALL.map(|layout| play(&map, layout, minutes))
                });
                let lot: Vec<_> = lot.iter().map(play).collect();
                lot.into_iter().map(|h| h.join().expect("a town fell over")).collect::<Vec<Played>>()
            })
        })
        .collect();
    for (seed, played) in seeds.iter().zip(&runs) {
        for (n, (layout, (rows, watch, refused))) in ALL.into_iter().zip(played).enumerate() {
            println!("seed {seed} {layout:?}");
            for (m, s) in rows.iter().enumerate() {
                sums[n][m] += i64::from(output(s));
                if m % step == step - 1 {
                    row(&format!("{layout:?}"), m, s);
                }
            }
            println!("    longest unexplained stand {} ticks {}; unplaced {refused}; new callings {:.1} per head a minute; at rest {:?}; longest {:?}", watch.worst, if watch.worst > 8 { &watch.who } else { "" }, watch.switched as f64 * 300.0 / watch.looks as f64, watch.resting, watch.rested);
            let share: Vec<String> = watch.spent.iter().zip(Calling::ALL).map(|(s, c)| {
                let all = s.iter().sum::<u64>().max(1);
                format!("{c:?} {}% of {:.0}", s[1] * 100 / all, all as f64 / (minutes as f64 * 300.0))
            }).collect();
            println!("    on the road: {}", share.join(", "));
        }
    }
    println!("\noutput in gold worth, mean of {} seeds, cumulative by minute", seeds.len());
    for (n, layout) in ALL.into_iter().enumerate() {
        let line: Vec<String> = sums[n].iter().map(|s| format!("{:>6}", s / seeds.len() as i64)).collect();
        println!("{:>6} {}", format!("{layout:?}"), line.join(""));
    }
}

/// Everything that came into the stores, by its worth.
fn output(s: &Minute) -> i32 {
    [Good::Food, Good::Wood, Good::Stone, Good::Iron, Good::Gold, Good::Arms].iter().map(|&g| s.made.get(g) * market::worth(g) / 100).sum()
}

/// Ten minutes on each of many maps: does anybody stand without a reason, stay
/// at rest for the same reason for a minute, or carry one load for a minute?
fn sweep(seeds: u64) {
    let next = std::sync::atomic::AtomicU64::new(1);
    let rows = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if seed > seeds {
                    return;
                }
                let theatre = Theatre::ALL[seed as usize / 4 % Theatre::ALL.len()];
                let layout = ALL[seed as usize % 4];
                let map = Arc::new(GameMap::generate(MapSpec { seed, theatre, players: 1 }));
                let mut app = begin(map, 1);
                let (mut steward, mut watch) = (Steward::new(1, layout), Watch::default());
                for _ in 0..10 * 60 * TICKS_PER_SECOND {
                    steward.think(app.world_mut());
                    step(app.world_mut());
                    if app.world().resource::<Tick>().0 % 4 == 1 {
                        watch.look(app.world_mut());
                    }
                }
                let broken = invariants::check(app.world());
                let t = *get::<Tally>(app.world(), 1).unwrap();
                rows.lock().unwrap().push((seed, format!(
                    "{seed:>3} {theatre:?} {layout:?}: built {} raised {} gathered {} unplaced {}; unexplained {} ticks; longest load {} s{}; longest rest {:?}; {broken:?}",
                    t.built, t.raised, t.gathered, steward.refused, watch.worst, watch.carried / TICKS_PER_SECOND,
                    if watch.carried > 1200 { &watch.carrier } else { "" }, watch.rested,
                ), watch.worst, watch.carried));
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort();
    rows.iter().for_each(|r| println!("{}", r.1));
    println!("worst of {} maps: unexplained {} ticks, one load {} s", rows.len(), rows.iter().map(|r| r.2).max().unwrap_or(0), rows.iter().map(|r| r.3).max().unwrap_or(0) / TICKS_PER_SECOND);
}

/// The match a soak plays: a player who does nothing against three Hard bots.
fn soaked(spec: MapSpec) -> bevy_app::App {
    let mut app = bevy_app::App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    let seats = (0..u64::from(spec.players))
        .map(|i| SeatSetup {
            player: i + 1,
            name: format!("Seat {i}"),
            faction: if i % 2 == 0 { Faction::Ayyubid } else { Faction::Crusader },
            team: i as u8,
            control: match i {
                0 => Control::Human,
                _ => Control::Bot { difficulty: Difficulty::Hard, persona: Persona::ALL[(i as usize - 1) % Persona::ALL.len()] },
            },
        })
        .collect();
    let begin = PlayerCommand::Begin(MatchSetup { map: spec, rules: Rules::default(), seats });
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, begin));
    app
}

/// Every town is looked at each twenty seconds. One where more than half are at
/// rest is described, and all the time spent at rest is counted by its reason.
fn idle(args: &[String]) {
    let seeds: Vec<u64> = args.first().map_or(vec![8], |a| a.split(',').filter_map(|s| s.parse().ok()).collect());
    let theatre = args.get(1).and_then(|n| Theatre::ALL.iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(n))).copied().unwrap_or_default();
    let minutes: u64 = std::env::var("TOWN_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(20);
    let told = |seed: u64| {
        let mut app = soaked(MapSpec { seed, theatre, players: 4 });
        let mut said = String::new();
        let mut why: BTreeMap<String, u64> = BTreeMap::new();
        let (mut heads, mut crowds) = (0, [0; 5]);
        for t in 1..=minutes * 60 * TICKS_PER_SECOND {
            let w = app.world_mut();
            step(w);
            if w.resource::<Match>().winner.is_some() {
                break;
            }
            if t % 400 != 0 {
                continue;
            }
            for player in 2..=4u64 {
                let hands: Vec<Settler> = w.query::<(&Settler, &Owner)>().iter(w).filter(|h| h.1.0 == player).map(|h| *h.0).collect();
                let mut now: BTreeMap<String, u64> = BTreeMap::new();
                for h in hands.iter().filter(|h| h.errand == Errand::Idle) {
                    *now.entry(format!("{:?}: {}", h.calling, h.wait.map_or("no reason".into(), |w| w.to_string()))).or_default() += 1;
                }
                let resting: u64 = now.values().sum();
                heads += hands.len() as u64;
                if hands.len() >= 4 && resting as usize * 2 > hands.len() {
                    crowds[player as usize] += 1;
                    let stock = get::<Treasury>(w, player).unwrap().0;
                    let policy = *get::<Policy>(w, player).unwrap();
                    let l = systems::ledger(w, player);
                    said += &format!(
                        "  {:>4.1} min seat {player}: {resting} of {} rest; shares {:?} callings {:?} room {}\n      stock {:?}\n      {now:?}\n",
                        t as f64 / 1200.0, hands.len(), policy.labour, l.callings, l.room, stock.0
                    );
                }
                for (k, n) in now {
                    *why.entry(k).or_default() += n;
                }
            }
        }
        let mut why: Vec<_> = why.into_iter().collect();
        why.sort_by_key(|w| std::cmp::Reverse(w.1));
        let top: Vec<_> = why.iter().take(6).map(|(k, n)| format!("      {:>4.1}% {k}", *n as f64 * 100.0 / heads as f64)).collect();
        format!("{theatre:?} {seed}: looks with most at rest {:?}\n{said}{}", &crowds[2..], top.join("\n"))
    };
    for lot in seeds.chunks(6) {
        std::thread::scope(|s| {
            let all: Vec<_> = lot.iter().map(|&seed| s.spawn(move || told(seed))).collect();
            all.into_iter().for_each(|m| println!("{}", m.join().expect("a match fell over")));
        });
    }
}

/// The parts of a tick, each ending where the next begins.
const PARTS: [(&str, SimSet); 8] = [
    ("command", SimSet::Command),
    ("know", SimSet::Know),
    ("think", SimSet::Think),
    ("march", SimSet::March),
    ("fight", SimSet::Fight),
    ("work", SimSet::Work),
    ("campaign", SimSet::Campaign),
    ("economy", SimSet::Economy),
];

/// When each part of the last tick was over.
#[derive(Resource)]
struct Laps([std::time::Instant; PARTS.len()]);

fn timed(mut app: bevy_app::App) -> bevy_app::App {
    app.insert_resource(Laps([std::time::Instant::now(); PARTS.len()]));
    let mut all = app.world_mut().resource_mut::<bevy_ecs::schedule::Schedules>();
    let schedule = all.get_mut(SimSchedule).expect("the plugin made it");
    for (n, (_, set)) in PARTS.into_iter().enumerate() {
        let lap = move |mut laps: ResMut<Laps>| laps.0[n] = std::time::Instant::now();
        match PARTS.get(n + 1) {
            Some(next) => schedule.add_systems(lap.after(set).before(next.1).ambiguous_with_all()),
            None => schedule.add_systems(lap.after(set).before(SimSet::Close).ambiguous_with_all()),
        };
    }
    app
}

fn spread(mut all: Vec<(f64, u64)>) -> String {
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let part = |of: f64| all[((all.len() - 1) as f64 * of) as usize].0;
    let mean = all.iter().map(|t| t.0).sum::<f64>() / all.len() as f64;
    let dear: Vec<_> = all.iter().rev().take(3).map(|t| (t.1, t.0 as u32)).collect();
    format!("mean {mean:>5.0} median {:>5.0} 99% {:>5.0} worst {:>5.0}   dearest {dear:?}", part(0.5), part(0.99), part(1.0))
}

/// A match is played for some minutes; the next one is then played several
/// times from there and each tick counts at its best, for the work is the same
/// every time and only the other programs differ.
fn cost(players: u64) {
    const TICKS: u64 = 1200;
    const WARM: u64 = 200;
    let map = Arc::new(GameMap::generate(MapSpec { seed: 1, theatre: Theatre::Outremer, players: players as u8 }));
    let minutes = std::env::var("TOWN_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(12);
    let mut first = begin(map.clone(), players);
    let mut stewards: Vec<Steward> = (1..=players).map(|p| Steward::new(p, ALL[1 + p as usize % 3])).collect();
    let mut since = std::time::Instant::now();
    for t in 1..=minutes * 60 * TICKS_PER_SECOND {
        let w = first.world_mut();
        stewards.iter_mut().for_each(|s| s.think(w));
        step(w);
        if t.is_multiple_of(60 * TICKS_PER_SECOND) {
            println!("minute {:>2}: {:.0} us a tick", t / 60 / TICKS_PER_SECOND, since.elapsed().as_micros() as f64 / 1200.0);
            since = std::time::Instant::now();
        }
    }
    let kept = save::save(first.world_mut());
    let mut best = vec![[f64::MAX; PARTS.len() + 1]; TICKS as usize];
    let mut crowd = (0, 0);
    for round in 1..=3 {
        let mut app = timed(begin(map.clone(), players));
        save::Loaded::read(&kept).expect("just written").restore(app.world_mut(), map.clone()).expect("the same ground");
        let mut stewards = stewards.clone();
        for t in 0..WARM + TICKS {
            let w = app.world_mut();
            stewards.iter_mut().for_each(|s| s.think(w));
            let start = std::time::Instant::now();
            step(w);
            let end = start.elapsed().as_nanos() as f64 / 1e3;
            let Some(best) = t.checked_sub(WARM).map(|t| &mut best[t as usize]) else { continue };
            let mut last = start;
            for (b, lap) in best.iter_mut().zip(w.resource::<Laps>().0) {
                *b = b.min(lap.duration_since(last).as_nanos() as f64 / 1e3);
                last = lap;
            }
            best[PARTS.len()] = best[PARTS.len()].min(end);
        }
        let w = app.world_mut();
        crowd = (w.query::<&Settler>().iter(w).count(), w.query::<&Soldier>().iter(w).count());
        println!("round {round} of 3 played");
    }
    println!("{players} players, {} settlers, {} soldiers; microseconds a tick", crowd.0, crowd.1);
    let at = minutes * 60 * TICKS_PER_SECOND + WARM + 1;
    for (n, name) in PARTS.iter().map(|p| p.0).chain(["whole"]).enumerate() {
        println!("{name:>9}: {}", spread(best.iter().zip(at..).map(|(b, t)| (b[n], t)).collect()));
    }
}

/// A plain town is ridden through for a minute in every three, by horse and foot
/// that nobody fights. Who dies, who comes too near, and how soon is the town
/// itself again? The same town left in peace is what it is held against.
fn raid(seeds: u64) {
    let seeds: Vec<u64> = (1..=seeds).collect();
    let rows: Vec<String> = seeds
        .chunks(6)
        .flat_map(|lot| {
            std::thread::scope(|s| {
                let lot: Vec<_> = lot.iter().map(|&seed| s.spawn(move || raided(seed))).collect();
                lot.into_iter().map(|h| h.join().expect("a town fell over")).collect::<Vec<_>>()
            })
        })
        .collect();
    rows.iter().for_each(|r| println!("{r}"));
}

fn raided(seed: u64) -> String {
    const MINUTE: u64 = 60 * TICKS_PER_SECOND;
    let map = Arc::new(GameMap::generate(MapSpec { seed, theatre: Theatre::Outremer, players: 2 }));
    let go = |raids: bool| {
        let mut app = begin(map.clone(), 2);
        let mut steward = Steward::new(1, Layout::Plain);
        let mut watch = Watch::default();
        let (mut band, mut dead, mut near, mut slow, mut before, mut away) = (Vec::new(), 0, 0u64, Vec::new(), 0, None);
        for t in 1..=16 * MINUTE {
            let w = app.world_mut();
            let mine = |w: &mut World| {
                let mut all: Vec<(u64, V2, Settler, bool)> = w
                    .query::<(&GameId, &Owner, &Body, &Settler, Has<Housed>)>()
                    .iter(w)
                    .filter(|s| s.1.0 == 1)
                    .map(|(id, _, b, s, h)| (id.0, b.pos, *s, h))
                    .collect();
                all.sort_unstable_by_key(|s| s.0);
                all
            };
            let busy = |all: &[(u64, V2, Settler, bool)]| all.iter().filter(|s| s.2.wait.is_none() && s.2.errand != Errand::Idle).count();
            steward.think(w);
            let turn = t.checked_sub(4 * MINUTE).map(|t| t % (3 * MINUTE));
            if raids && turn == Some(0) {
                before = busy(&mine(w));
                let mut farms: Vec<(u64, V2)> = w
                    .query::<(&GameId, &Owner, &Building)>()
                    .iter(w)
                    .filter(|b| b.1.0 == 1 && b.2.kind == BuildingKind::Farm && b.2.standing())
                    .map(|b| (b.0.0, b.2.centre()))
                    .collect();
                farms.sort_unstable_by_key(|f| f.0);
                let keep = map.seats()[0].keep.centre();
                let at = farms.last().map_or(keep, |f| f.1);
                let out = at.sub(keep);
                let far = out.len().max(Fx::ONE);
                let from = at.add(out.scale(Fx::from_num(26) / far));
                let from = map.nearest_open(Domain::Land, from, 20).unwrap_or(at);
                for kind in [CompanyKind::Mamluks, CompanyKind::Archers] {
                    let id = setup::raise_company(w, 2, kind, company_def(kind).men as usize, from, 0);
                    give(w, 2, PlayerCommand::Order { companies: vec![id], intent: Intent::to(Task::Advance, at), queued: false });
                    band.push(id);
                }
            }
            if raids && turn == Some(MINUTE) {
                for id in band.drain(..) {
                    give(w, 2, PlayerCommand::Disband { company: id });
                }
                away = Some(t);
            }
            let had = mine(w);
            step(w);
            if t % 4 == 1 {
                watch.look(w);
            }
            let all = mine(w);
            if raids && turn.is_some_and(|t| t < MINUTE) {
                for s in had.iter().filter(|s| !matches!(s.2.errand, Errand::Enlisting { .. }) && all.binary_search_by_key(&s.0, |a| a.0).is_err()) {
                    dead += 1;
                    if std::env::var("TOWN_DETAIL").is_ok() {
                        println!("{seed} {t} {:?} wait {:?} load {:?} from the Keep {}", s.2.errand, s.2.wait, s.2.load, dist(s.1, map.seats()[0].keep.centre()));
                    }
                }
                let foes: Vec<V2> = w.query::<(&Owner, &Body, &Soldier)>().iter(w).filter(|s| s.0.0 == 2).map(|s| s.1.pos).collect();
                near += all.iter().filter(|s| !s.3 && foes.iter().any(|f| dist2(*f, s.1) < fx!("36"))).count() as u64;
            }
            if away.is_some_and(|a| busy(&all) * 10 >= before * 9 || t > a + MINUTE) {
                slow.push((t - away.take().expect("just seen")) / TICKS_PER_SECOND);
            }
        }
        let w = app.world_mut();
        let broken = invariants::check(w);
        assert!(broken.is_empty(), "{broken:?}");
        let made = get::<Tally>(w, 1).unwrap().gathered;
        let people = w.query::<(&Owner, &Settler)>().iter(w).filter(|s| s.0.0 == 1).count();
        (made, people, dead, near / TICKS_PER_SECOND, slow, watch)
    };
    let (peace, war) = (go(false), go(true));
    format!(
        "seed {seed:>2}: gathered {} in peace, {} raided ({}%); people {} and {}; {} killed; {} man-seconds within 6 tiles; nine in ten back after {:?} s; unexplained {} ticks, longest load {} s",
        peace.0, war.0, war.0 * 100 / peace.0, peace.1, war.1, war.2, war.3, war.4, war.5.worst, war.5.carried / TICKS_PER_SECOND,
    )
}
