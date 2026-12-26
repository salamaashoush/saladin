//! Whole matches played by scripted generals of unequal strength, to see
//! whether a campaign has the shape it should: contests, swings and an end.
//!
//!   cargo run --release -p saladin-protocol --example match_arc -- [flags]
//!
//!     --matches N     how many (default 60)
//!     --players LIST  seat counts to rotate through (default 2,2,2,3,4,6,8)
//!     --teams         pair the players into two teams
//!     --even          give every player the same town
//!     --theatre NAME  only this ground (default: rotate the land theatres)
//!     --seed N        first map seed (default 1)
//!     --list          a line for every match
//!     --watch N       play only match N and print it minute by minute
//!     --cost          print what a tick costs at 8 players and stop

mod general;
mod stand_in;

use bevy_app::App;
use general::{BENTS, Bent, General};
use saladin_protocol::Event;
use saladin_protocol::systems::Lay;
use saladin_protocol::*;
use saladin_sim::cause::TOLLS;
use saladin_sim::*;
use stand_in::{Dice, Town, Towns};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const THREADS: usize = 6;
const MINUTE: u64 = 60 * TICKS_PER_SECOND;
const LIMIT: u64 = 85 * MINUTE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    City,
    Strangled,
    Field,
    Keep,
    Terms,
}

struct Played {
    players: usize,
    ended: bool,
    ticks: u64,
    /// Cause of the best team against the winner's, at each minute.
    lead: Vec<i32>,
    behind_at_half: bool,
    well_behind_at_half: bool,
    city_takes: usize,
    city_first: Option<u64>,
    gap_at: u64,
    path: Path,
    contact: Option<u64>,
    gap: u64,
    raids: usize,
    caravans: usize,
    calls: usize,
    moved_seats: usize,
    /// The most battered any Keep was, in shares of its walls.
    worst_keep: f64,
    richest_won: bool,
    bent: Bent,
    crusader: bool,
    men: usize,
    tolls: [i64; TOLLS],
}

struct Flags {
    matches: usize,
    players: Vec<usize>,
    teams: bool,
    even: bool,
    theatre: Option<Theatre>,
    seed: u64,
    watch: Option<usize>,
    cost: bool,
    list: bool,
}

fn flags() -> Flags {
    let mut f = Flags {
        matches: 60,
        players: vec![2, 2, 2, 3, 4, 6, 8],
        teams: false,
        even: false,
        theatre: None,
        seed: 1,
        watch: None,
        cost: false,
        list: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--matches" => f.matches = value().parse().expect("a number"),
            "--players" => f.players = value().split(',').map(|n| n.parse().expect("a number")).collect(),
            "--teams" => f.teams = true,
            "--even" => f.even = true,
            "--theatre" => {
                let name = value();
                f.theatre = Theatre::ALL.iter().copied().find(|t| format!("{t:?}").eq_ignore_ascii_case(&name));
                assert!(f.theatre.is_some(), "no theatre is called {name}");
            }
            "--seed" => f.seed = value().parse().expect("a number"),
            "--watch" => f.watch = Some(value().parse().expect("a number")),
            "--cost" => f.cost = true,
            "--list" => f.list = true,
            other => panic!("unknown flag {other}"),
        }
    }
    f
}

fn begin(map: Arc<GameMap>, players: usize, teams: bool, swap: bool) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    let seats = (0..players)
        .map(|i| SeatSetup {
            player: i as u64 + 1,
            name: format!("Salama {}", i + 1),
            faction: if (i % 2 == 0) != swap { Faction::Crusader } else { Faction::Ayyubid },
            // Four teams at most, so eight players always share sides.
            team: if teams { i as u8 % 2 } else { i as u8 % MAX_TEAMS },
            control: Control::Human,
        })
        .collect();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    app.insert_resource(Map(map));
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup)));
    step(app.world_mut());
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    app
}

fn team_cause(app: &App) -> Vec<(u8, i32)> {
    let mut out: Vec<(u8, i32)> = Vec::new();
    for s in systems::standings(app.world()) {
        let left = if s.fallen_at.is_some() { 0 } else { s.cause };
        match out.iter_mut().find(|t| t.0 == s.team) {
            Some(t) => t.1 = t.1.max(left),
            None => out.push((s.team, left)),
        }
    }
    out.sort_unstable();
    out
}

fn play(map: Arc<GameMap>, players: usize, n: usize, f: &Flags) -> Played {
    let mut app = begin(map, players, f.teams, n % 2 == 1);
    let mut dice = Dice(Rng::new(0x9e37 + n as u32 * 7919));
    let mut worth: Vec<f64> = (0..players).map(|_| if f.even { 1.0 } else { 0.8 + 0.45 * dice.roll() }).collect();
    if n % 2 == 1 {
        worth.reverse();
    }
    let mut generals: Vec<General> = (0..players)
        .map(|i| {
            let bent = BENTS[((dice.roll() * 4.0) as usize).min(3)];
            General::new(i as u64 + 1, bent, 0.15 + 0.35 * dice.roll())
        })
        .collect();
    let towns = worth.iter().enumerate().map(|(i, &w)| Town::new(i as u64 + 1, w)).collect();
    app.insert_resource(Towns(towns)).insert_resource(dice);
    // Hashing is measured elsewhere, and trees are nobody's business here.
    app.insert_resource(rows::Rows::default());
    let nodes: Vec<u64> = app.world_mut().query::<(&GameId, &Node)>().iter(app.world()).map(|(id, _)| id.0).collect();
    nodes.into_iter().for_each(|id| despawn(app.world_mut(), id));
    stand_in::add(&mut app);

    let city = Lay::read(app.world()).city().map(|c| c.0);
    let (mut city_takes, mut raids, mut caravans, mut calls, mut moved) = (0, 0, 0, 0, 0);
    let (mut contact, mut last, mut gap) = (None, 3 * MINUTE, 0);
    let mut curve: Vec<Vec<(u8, i32)>> = Vec::new();
    let mut surrendered: Vec<u64> = Vec::new();
    let mut blood: std::collections::VecDeque<u64> = Default::default();
    let mut men = 0;
    let (mut city_first, mut gap_at) = (None, 0);
    let mut worst_keep = 1.0f64;
    loop {
        let tick = app.world().resource::<Tick>().0;
        for (i, g) in generals.iter_mut().enumerate() {
            if tick % 80 == (i as u64 * 9) % 80 {
                g.think(app.world_mut());
            }
        }
        let quits: Vec<u64> = app
            .world()
            .resource::<CommandQueue>()
            .0
            .iter()
            .filter(|(_, c)| *c == PlayerCommand::Capitulate)
            .map(|q| q.0)
            .collect();
        surrendered.extend(quits);
        step(app.world_mut());
        let mut news = false;
        for e in &app.world().resource::<Chronicle>().0 {
            news |= match *e {
                Event::SiteTaken { site, .. } => {
                    if Some(site) == city {
                        city_takes += 1;
                        city_first.get_or_insert(tick);
                    }
                    true
                }
                Event::Fell { .. } => {
                    contact.get_or_insert(tick);
                    blood.push_back(tick);
                    while blood.front().is_some_and(|&t| t + 10 * TICKS_PER_SECOND < tick) {
                        blood.pop_front();
                    }
                    blood.len() >= 5
                }
                Event::CaravanTaken { .. } => {
                    raids += 1;
                    true
                }
                Event::CaravanSent { .. } => {
                    caravans += 1;
                    false
                }
                Event::CallTaken { .. } => {
                    calls += 1;
                    true
                }
                Event::SeatMoved { .. } => {
                    moved += 1;
                    true
                }
                Event::SiteThreatened { .. }
                | Event::CommanderDown { .. }
                | Event::RealmFell { .. }
                | Event::CityHailed { .. }
                | Event::KeepHailed { .. }
                | Event::Shattered { .. } => true,
                _ => false,
            };
        }
        if news && tick > last {
            if tick - last > gap {
                (gap, gap_at) = (tick - last, last);
            }
            last = tick;
        }
        if tick.is_multiple_of(MINUTE) {
            curve.push(team_cause(&app));
            let lay = Lay::read(app.world());
            men = men.max(lay.bands.iter().filter(|b| b.owner != 0).map(|b| b.men as usize).sum::<usize>() / players);
            for (h, b) in app.world_mut().query::<(&Health, &Building)>().iter(app.world()) {
                if b.kind == BuildingKind::Keep {
                    worst_keep = worst_keep.min(f64::from(h.hp) / f64::from(h.max));
                }
            }
            if f.watch.is_some() {
                watch(&app, &lay, &generals, tick);
            }
        }
        if app.world().resource::<Match>().phase == Phase::Over || tick >= LIMIT {
            break;
        }
    }
    let m = app.world().resource::<Match>().clone();
    let ticks = if m.phase == Phase::Over { m.ended_at } else { LIMIT };
    gap = gap.max(ticks.saturating_sub(last));
    let winner = m.winner.unwrap_or(u8::MAX);
    let lead: Vec<i32> = curve
        .iter()
        .map(|c| {
            let of = |ours: bool| c.iter().filter(|t| (t.0 == winner) == ours).map(|t| t.1).max().unwrap_or(0);
            of(true) - of(false)
        })
        .collect();
    let half = lead.get((ticks / 2 / MINUTE) as usize).copied().unwrap_or(0);
    let ends = systems::standings(app.world());
    let last_out = ends.iter().filter(|s| s.team != winner).max_by_key(|s| (s.fallen_at, s.player)).map_or(1, |s| s.player);
    let mut tolls = [0; TOLLS];
    for s in &ends {
        for (sum, t) in tolls.iter_mut().zip(get::<Cause>(app.world(), s.player).expect("a realm has a cause").tolls) {
            *sum += i64::from(t);
        }
    }
    let first = ends.iter().find(|s| s.team == winner).map_or(1, |s| s.player) as usize - 1;
    let of_team = |t: u8| -> f64 {
        let w: Vec<f64> = ends.iter().filter(|s| s.team == t).map(|s| worth[s.player as usize - 1]).collect();
        w.iter().sum::<f64>() / w.len().max(1) as f64
    };
    let best_rival = ends.iter().filter(|s| s.team != winner).map(|s| of_team(s.team)).fold(0.0, f64::max);
    if f.watch.is_some() {
        println!("winner team {winner}, last out player {last_out} by {:?}", path(&app, last_out, &surrendered));
    }
    Played {
        players,
        ended: m.phase == Phase::Over,
        ticks,
        behind_at_half: half < 0,
        well_behind_at_half: half <= -200,
        lead,
        city_takes,
        city_first,
        gap_at,
        path: path(&app, last_out, &surrendered),
        contact,
        gap,
        raids,
        caravans,
        calls,
        moved_seats: moved,
        worst_keep,
        richest_won: of_team(winner) >= best_rival,
        bent: generals[first].bent,
        crusader: get::<Realm>(app.world(), first as u64 + 1).is_some_and(|r| r.faction == Faction::Crusader),
        men,
        tolls,
    }
}

/// How the last realm to fall was beaten: what cost it most.
fn path(app: &App, loser: u64, surrendered: &[u64]) -> Path {
    if surrendered.contains(&loser) {
        return Path::Terms;
    }
    let c = get::<Cause>(app.world(), loser).expect("a realm has a cause");
    let t = |x: Toll| c.tolls[x as usize];
    if c.left > 0 || t(Toll::Keep) > 0 {
        return Path::Keep;
    }
    let field = t(Toll::Dead) + t(Toll::Companies) + t(Toll::Commander);
    let city = t(Toll::City) + t(Toll::Country) + t(Toll::Open);
    // The surcharge is a fifth of a full drain, so this much of it means the
    // holder had the wider country for nearly the whole siege.
    let country = t(Toll::Country) * 6 >= t(Toll::City);
    match (field > city, country) {
        (true, _) => Path::Field,
        (false, true) => Path::Strangled,
        (false, false) => Path::City,
    }
}

fn watch(app: &App, lay: &Lay, generals: &[General], tick: u64) {
    if tick == MINUTE {
        println!("{}", generals.iter().map(|g| format!("{} {:?} blur {:.2}", g.player, g.bent, g.blur)).collect::<Vec<_>>().join(", "));
        for s in &lay.sides {
            println!("seat {} at {:?}", s.id, s.seat.map(|x| Tile::under(x.at)));
        }
        for s in &lay.sites {
            println!("{:?} at {:?}", s.2.kind, s.2.at);
        }
        println!("min | per player: cause, companies, sites (linked), food/gold | City");
    }
    let row: Vec<String> = lay
        .sides
        .iter()
        .zip(generals)
        .map(|(s, g)| {
            let bands = lay.bands.iter().filter(|b| b.owner == s.id).count();
            let sites: Vec<_> = lay.sites.iter().filter(|x| x.1 == s.id).collect();
            let linked = sites.iter().filter(|x| x.2.linked).count();
            let t = get::<Treasury>(app.world(), s.id).expect("a realm has a treasury").0;
            let c = get::<Cause>(app.world(), s.id).expect("a realm has a cause").left / 10;
            let strain = lay.bands.iter().filter(|b| b.owner == s.id).filter_map(|b| get::<Supply>(app.world(), b.id));
            let dry = strain.clone().filter(|s| s.thirst >= water::THIRSTY).count();
            format!("{c:>4} {bands:>2}c {}({linked})s {}f {}g {dry}dry {:?}", sites.len(), t.get(Good::Food), t.get(Good::Gold), g.aim)
        })
        .collect();
    let holder = lay.city().map_or(0, |c| c.1);
    println!("{:>3} | {} | {holder}", tick / MINUTE, row.join(" | "));
}

fn quantile(mut v: Vec<f64>, q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() { 0.0 } else { v[((v.len() - 1) as f64 * q).round() as usize] }
}

fn share(all: &[&Played], f: impl Fn(&Played) -> bool) -> f64 {
    all.iter().filter(|p| f(p)).count() as f64 * 100.0 / all.len().max(1) as f64
}

fn report(name: &str, all: &[&Played]) {
    let mins = |p: &Played| p.ticks as f64 / MINUTE as f64;
    let q = |f: &dyn Fn(&Played) -> f64, at: f64| quantile(all.iter().map(|p| f(p)).collect(), at);
    println!("\n{name}: {} matches", all.len());
    println!("  ended                 {:.0}%, within 45 minutes {:.0}%", share(all, |p| p.ended), share(all, |p| p.ended && p.ticks <= 45 * MINUTE));
    println!(
        "  length, minutes       p10 {:.1}  median {:.1}  p90 {:.1}  longest {:.1}",
        q(&mins, 0.1), q(&mins, 0.5), q(&mins, 0.9), q(&mins, 1.0)
    );
    println!("  behind at half time   {:.0}% of winners, by 20 Cause or more {:.0}%", share(all, |p| p.behind_at_half), share(all, |p| p.well_behind_at_half));
    println!("  richer side won       {:.0}%", share(all, |p| p.richest_won));
    println!("  Crusader won          {:.0}%", share(all, |p| p.crusader));
    let first = |p: &Played| p.city_first.map_or(99.0, |t| t as f64 / MINUTE as f64);
    println!("  City first taken at   median {:.1}  p90 {:.1}", q(&first, 0.5), q(&first, 0.9));
    let takes = |p: &Played| p.city_takes as f64;
    println!("  City taken, times     p10 {:.0}  median {:.0}  p90 {:.0}", q(&takes, 0.1), q(&takes, 0.5), q(&takes, 0.9));
    let paths = [Path::City, Path::Strangled, Path::Field, Path::Keep, Path::Terms];
    let row: Vec<String> = paths.iter().map(|&w| format!("{w:?} {:.0}%", share(all, |p| p.path == w))).collect();
    println!("  won by                {}", row.join("  "));
    let bents: Vec<String> = BENTS.iter().map(|&b| format!("{b:?} {:.0}%", share(all, |p| p.bent == b))).collect();
    println!(
        "  a Keep was attacked   in {:.0}%, brought under half in {:.0}%, lost in {:.0}%",
        share(all, |p| p.worst_keep < 1.0 || p.moved_seats > 0),
        share(all, |p| p.worst_keep < 0.5 || p.moved_seats > 0),
        share(all, |p| p.tolls[Toll::Keep as usize] > 0)
    );
    println!("  winner's bent         {}", bents.join("  "));
    let gap = |p: &Played| p.gap as f64 / 20.0;
    println!("  longest quiet, s      median {:.0}  p90 {:.0}  worst {:.0}", q(&gap, 0.5), q(&gap, 0.9), q(&gap, 1.0));
    let contact = |p: &Played| p.contact.map_or(99.0, |t| t as f64 / MINUTE as f64);
    println!("  first blood, minutes  median {:.1}  p90 {:.1}", q(&contact, 0.5), q(&contact, 0.9));
    let mean = |f: &dyn Fn(&Played) -> usize| all.iter().map(|p| f(p) as f64).sum::<f64>() / all.len().max(1) as f64;
    println!(
        "  per match             {:.1} caravans, {:.1} raided, {:.1} calls, {:.1} seats moved, peak {:.0} men a player",
        mean(&|p| p.caravans), mean(&|p| p.raids), mean(&|p| p.calls), mean(&|p| p.moved_seats), mean(&|p| p.men)
    );
    let total: i64 = all.iter().flat_map(|p| p.tolls).sum();
    let tolls: Vec<String> = Toll::ALL
        .iter()
        .map(|&t| format!("{t:?} {:.0}%", all.iter().map(|p| p.tolls[t as usize]).sum::<i64>() as f64 * 100.0 / total.max(1) as f64))
        .collect();
    println!("  cause lost to         {}", tolls.join("  "));
    // Who leads by at least 5% of a full Cause, and how often he goes on to win.
    let curve: Vec<String> = [6usize, 10, 14, 18, 22, 25]
        .iter()
        .map(|&m| {
            let led: Vec<bool> = all.iter().filter_map(|p| p.lead.get(m)).filter(|l| l.abs() >= 500).map(|l| *l > 0).collect();
            let won = led.iter().filter(|&&w| w).count();
            format!("{m}': {:.0}% of {}", won as f64 * 100.0 / led.len().max(1) as f64, led.len())
        })
        .collect();
    println!("  leader goes on to win {}", curve.join("  "));
}

/// Real rows for eight armies on the move, timed with and without the campaign.
fn cost() {
    let map = Arc::new(GameMap::generate(MapSpec { seed: 3, theatre: Theatre::Outremer, players: 8 }));
    let mut times = Vec::new();
    for rules in [Rules::ALL, Rules::ALL.without(Rules::CAMPAIGN)] {
        let mut app = begin(map.clone(), 8, false, false);
        app.world_mut().resource_mut::<Match>().rules = rules;
        let lay = Lay::read(app.world());
        for (n, s) in lay.sites.iter().enumerate() {
            let e = entity(app.world(), s.0).expect("a site");
            app.world_mut().entity_mut(e).insert(Owner(n as u64 % 8 + 1));
        }
        for side in &lay.sides {
            let at = side.seat.expect("a seat").at;
            for _ in 0..16 {
                setup::raise_company(app.world_mut(), side.id, CompanyKind::Sergeants, 12, at, 0);
            }
        }
        for _ in 0..200 {
            step(app.world_mut());
        }
        // Whole seconds against the ticks between them: the campaign's own
        // systems run on every 20th and the larder on every 40th.
        let mut kinds: HashMap<u64, Vec<f64>> = HashMap::new();
        for _ in 0..1600 {
            let tick = app.world().resource::<Tick>().0;
            let kind = if tick.is_multiple_of(40) { 40 } else if tick.is_multiple_of(20) { 20 } else if tick % 20 == 10 { 10 } else { 1 };
            let start = std::time::Instant::now();
            step(app.world_mut());
            kinds.entry(kind).or_default().push(start.elapsed().as_secs_f64() * 1e6);
        }
        times.push(kinds);
    }
    println!("microseconds a tick, median and p99, 8 players x 200 men standing");
    for (name, k) in ["campaign on", "campaign off"].iter().zip(&times) {
        for (what, kind) in [("plain tick", 1), ("every 20th", 20), ("every 40th", 40)] {
            println!("  {name:<13} {what}  {:>7.0} {:>7.0}", quantile(k[&kind].clone(), 0.5), quantile(k[&kind].clone(), 0.99));
        }
    }
}

fn main() {
    let f = flags();
    if f.cost {
        return cost();
    }
    let land = [Theatre::Outremer, Theatre::Orontes, Theatre::Taurus];
    let grounds: Mutex<HashMap<MapSpec, Arc<GameMap>>> = Mutex::default();
    let next = AtomicUsize::new(f.watch.unwrap_or(0));
    let done: Mutex<Vec<(usize, Played)>> = Mutex::default();
    let matches = f.watch.map_or(f.matches, |n| n + 1);
    std::thread::scope(|s| {
        for _ in 0..THREADS.min(matches) {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= matches {
                        return;
                    }
                    let players = f.players[n / 2 % f.players.len()];
                    // Every pairing is played twice on one ground, sides swapped.
                    let spec = MapSpec {
                        seed: f.seed + (n as u64 / 2) % 24,
                        theatre: f.theatre.unwrap_or(land[n / 2 % land.len()]),
                        players: players as u8,
                    };
                    let known = grounds.lock().expect("no thread died").get(&spec).cloned();
                    let map = known.unwrap_or_else(|| {
                        let map = Arc::new(GameMap::generate(spec));
                        grounds.lock().expect("no thread died").insert(spec, map.clone());
                        map
                    });
                    let played = play(map, players, n, &f);
                    done.lock().expect("no thread died").push((n, played));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no thread died");
    done.sort_unstable_by_key(|d| d.0);
    let all: Vec<&Played> = done.iter().map(|d| &d.1).collect();
    if f.list {
        for (n, p) in &done {
            let at = |t: u64| t as f64 / MINUTE as f64;
            println!(
                "{n:>3}: {} players, {:.1} min, {:?}, City first at {:.1} and {} times, quiet {} s from {:.1}, ahead by {:?}",
                p.players, at(p.ticks), p.path, p.city_first.map_or(0.0, at), p.city_takes, p.gap / 20, at(p.gap_at),
                p.lead.iter().step_by(4).map(|l| l / 10).collect::<Vec<_>>()
            );
        }
    }
    report("all", &all);
    let mut sizes = f.players.clone();
    sizes.sort_unstable();
    sizes.dedup();
    if sizes.len() > 1 {
        for n in sizes {
            report(&format!("{n} players"), &all.iter().copied().filter(|p| p.players == n).collect::<Vec<_>>());
        }
    }
}
