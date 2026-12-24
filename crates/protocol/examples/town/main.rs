//! Plays a town for ten minutes under three layouts and prints it minute by
//! minute.
//!
//! town [play] [seed,seed,..] [theatre]   the comparison
//! TOWN_MINUTES=20 plays longer; TOWN_DETAIL=1 lists every hold-up at the end.
//!
//! town sweep [seeds]                     looks for anybody stuck, on any ground
//! town cost [players]                    what a tick of it costs

mod plan;

use plan::*;
use saladin_protocol::*;
use saladin_sim::*;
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
        // What a sale or a cancelled order brings in was not made here.
        let traded = w.resource::<CommandQueue>().0.iter().any(|(_, c)| matches!(c, PlayerCommand::Trade { .. }));
        step(w);
        let now = get::<Treasury>(w, 1).unwrap().0;
        for (m, (a, b)) in made.0.iter_mut().zip(now.0.iter().zip(last.0)) {
            *m += if traded { 0 } else { (a - b).max(0) };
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

fn detail(w: &mut bevy_ecs::world::World) {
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
    if args.first().is_some_and(|a| a == "cost") {
        return cost(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(8));
    }
    let args = &args[usize::from(args.first().is_some_and(|a| a == "play"))..];
    let seeds: Vec<u64> = args.first().map_or(vec![1, 2, 3], |a| a.split(',').filter_map(|s| s.parse().ok()).collect());
    let theatre = args.get(1).and_then(|n| Theatre::ALL.iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(n))).copied().unwrap_or_default();
    println!("       min |  people mood |  made: food grain flour  wood stone  iron  arms | stock: food wood gold | built men | resting");
    let minutes = std::env::var("TOWN_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(10);
    let mut sums = [const { Vec::<i64>::new() }; 3];
    sums.iter_mut().for_each(|s| s.resize(minutes as usize, 0));
    for &seed in &seeds {
        let map = Arc::new(GameMap::generate(MapSpec { seed, theatre, players: 1 }));
        for (n, layout) in ALL.into_iter().enumerate() {
            println!("seed {seed} {layout:?}");
            let (rows, watch, refused) = play(&map, layout, minutes);
            for (m, s) in rows.iter().enumerate() {
                row(&format!("{layout:?}"), m, s);
                sums[n][m] += i64::from(output(s));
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
                let theatre = Theatre::ALL[seed as usize % Theatre::ALL.len()];
                let layout = ALL[seed as usize % 3];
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

fn cost(players: u64) {
    let map = Arc::new(GameMap::generate(MapSpec { seed: 1, theatre: Theatre::Outremer, players: players as u8 }));
    let mut app = begin(map, players);
    let mut stewards: Vec<Steward> = (1..=players).map(|p| Steward::new(p, Layout::Plain)).collect();
    for _ in 0..12 * 60 * TICKS_PER_SECOND {
        stewards.iter_mut().for_each(|s| s.think(app.world_mut()));
        step(app.world_mut());
    }
    let (mut town, mut rest) = (Vec::new(), Vec::new());
    for _ in 0..2400 {
        let w = app.world_mut();
        let working = w.resource::<Tick>().0.is_multiple_of(4);
        let start = std::time::Instant::now();
        step(w);
        if working { &mut town } else { &mut rest }.push(start.elapsed().as_nanos() as f64 / 1e3);
    }
    let part = |v: &mut Vec<f64>, of: f64| {
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * of) as usize]
    };
    let w = app.world_mut();
    let (settlers, soldiers) = (w.query::<&Settler>().iter(w).count(), w.query::<&Soldier>().iter(w).count());
    let (a, b) = (part(&mut town, 0.5), part(&mut rest, 0.5));
    println!("{players} players, {settlers} settlers, {soldiers} soldiers");
    println!("tick without town work: median {b:.0} us; with it: median {a:.0}, 90% {:.0}, 99% {:.0}, worst {:.0} us", part(&mut town, 0.9), part(&mut town, 0.99), part(&mut town, 1.0));
    println!("the town adds {:.0} us per tick on average", (a - b) / 4.0);
}
