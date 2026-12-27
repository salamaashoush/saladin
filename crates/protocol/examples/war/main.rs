//! Bots at war, with nobody watching but this. Plays matches as fast as the
//! machine allows and reports what a player across the table would have seen.
//!
//!   war tell  [seed] [minutes]            one match, minute by minute, and the
//!                                         story in the bots' own words
//!   war duel  [seeds] [minutes]           harder against easier, over many seeds
//!   war ends  [matches] [minutes]         whole matches of PLAYERS seats, the
//!                                         last IDLE of them empty: how each ended
//!   war keep  [seed] [minutes] <file>     a match so far, saved for the client
//!   war cost  [seed] [minutes]            the price of seven bots, tick by tick
//!
//!   war gap   [seeds] [minutes]           the two sides under equal bots, each
//!                                         in either seat: who is ahead, and at what
//!
//! `WITHOUT` leaves rules out: 0 fog, 1 water, 2 councils, 3 calls, 4 mood.
//! `WATCH`, `FROM` and `STEP` follow one player's companies in `tell`.
//! Without a `THEATRE` the seed picks one.
//! `PLAYERS`, `THEATRE`, `LEVELS` (e.g. 210) and `PERSONAS` (e.g. 0123) set the table.
//! `SIDE` 0 or 1 makes everybody Crusader or Ayyubid; 3 seats the Ayyubids first.

use bevy_app::App;
use bevy_ecs::prelude::{IntoScheduleConfigs, Resource, World};
use saladin_protocol::systems::bot;
use saladin_protocol::*;
use saladin_sim::mind::{Goal, Turn};
use saladin_sim::*;
use bevy_ecs::relationship::RelationshipTarget;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn digits(name: &str) -> Vec<u8> {
    std::env::var(name).unwrap_or_default().bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect()
}

fn number(name: &str, or: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

#[derive(Resource, Default)]
struct Watch {
    began: Option<Instant>,
    spent: Vec<Duration>,
}

struct Table {
    app: App,
    players: u64,
}

impl Table {
    fn set(seed: u64, players: u8, levels: &[u8], personas: &[u8], side: u64) -> Table {
        let theatre = Theatre::ALL[number("THEATRE", seed % 4) as usize % Theatre::ALL.len()];
        let map = MapSpec { seed, theatre, players };
        let ground = Arc::new(GameMap::generate(map));
        let pick = |of: &[u8], n: usize, or: u8| of.get(n % of.len().max(1)).copied().unwrap_or(or);
        let seats = (0..players)
            .map(|n| SeatSetup {
                player: if number("FLIP", 0) == 1 { u64::from(players - n) } else { u64::from(n) + 1 },
                name: format!("Salama {}", n + 1),
                faction: if side == 0 || side >= 2 && u64::from(n % 2) == side - 2 { Faction::Crusader } else { Faction::Ayyubid },
                team: n % number("TEAMS", 4) as u8,
                control: if u64::from(n) + number("IDLE", 0) >= u64::from(players) { Control::Human } else { Control::Bot {
                    difficulty: Difficulty::from_u8(pick(levels, usize::from(n), 2)).unwrap(),
                    persona: Persona::from_u8(pick(personas, usize::from(n), n % 4)).unwrap(),
                } },
            })
            .collect();
        let mut app = App::new();
        app.add_plugins(SimPlugin).insert_resource(Map(ground)).init_resource::<Watch>();
        app.edit_schedule(SimSchedule, |s| {
            let begin = |w: &mut World| w.resource_mut::<Watch>().began = Some(Instant::now());
            let end = |w: &mut World| {
                let mut watch = w.resource_mut::<Watch>();
                let spent = watch.began.take().map_or(Duration::ZERO, |b| b.elapsed());
                watch.spent.push(spent);
            };
            s.add_systems((begin.after(SimSet::Know).before(SimSet::Think), end.after(SimSet::Think).before(SimSet::March)));
        });
        let rules = [Rules::FOG, Rules::WATER, Rules::COUNCIL, Rules::CALLS, Rules::MOOD];
        let without = std::env::var("WITHOUT").unwrap_or_default();
        let rules = without.bytes().filter_map(|n| rules.get(usize::from(n) - 48)).fold(Rules::ALL, |all, &r| all.without(r));
        let setup = MatchSetup { map, rules, seats };
        app.world_mut().resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup)));
        Table { app, players: u64::from(players) }
    }

    fn world(&mut self) -> &mut World {
        self.app.world_mut()
    }

    fn over(&mut self) -> bool {
        self.world().resource::<Match>().phase == Phase::Over
    }
}

/// What one match came to.
#[derive(Default)]
struct Log {
    sea: BTreeMap<&'static str, u32>,
    refused: BTreeMap<String, u32>,
    first_blow: Option<u64>,
    /// By player: plans begun, dropped, failed, won.
    plans: BTreeMap<u64, [u32; 4]>,
    read: BTreeMap<u64, u64>,
}

impl Log {
    fn watch(&mut self, t: &mut Table) {
        let players = t.players;
        let w = t.world();
        let tick = w.resource::<Tick>().0;
        for r in &w.resource::<Refusals>().0 {
            *self.refused.entry(format!("{r:?}").chars().take(150).collect()).or_default() += 1;
        }
        for e in &w.resource::<Chronicle>().0 {
            let name = match e {
                Event::Rammed { .. } => "rammings",
                Event::ShipTaken { .. } => "ships taken",
                Event::HarbourShut { .. } => "harbours shut",
                _ => continue,
            };
            *self.sea.entry(name).or_default() += 1;
        }
        let shed = w.resource::<Chronicle>().0.iter().any(|e| matches!(e, Event::Fell { .. }));
        if shed && self.first_blow.is_none() {
            self.first_blow = Some(tick);
        }
        if tick.is_multiple_of(20) {
            for p in 1..=players {
                let Some(mind) = get::<Mind>(w, p) else { continue };
                let last = self.read.entry(p).or_default();
                let new = mind.journal.iter().filter(|j| j.tick >= *last && j.tick < tick);
                let quiet = |g| matches!(g, Goal::Settle | Goal::Fortify);
                let row = self.plans.entry(p).or_default();
                for j in new.filter(|j| !quiet(j.goal)) {
                    match j.turn {
                        Turn::Began => row[0] += 1,
                        Turn::Dropped => row[1] += 1,
                        Turn::Failed => row[2] += 1,
                        Turn::Won => row[3] += 1,
                        _ => {}
                    }
                }
                *last = tick;
            }
        }
    }
}

fn count<T: bevy_ecs::component::Component>(w: &mut World, p: u64, ok: impl Fn(&T) -> bool) -> usize {
    w.query::<(&Owner, &T)>().iter(w).filter(|(o, t)| o.0 == p && ok(t)).count()
}

fn row(w: &mut World, p: u64) -> String {
    let Some(realm) = get::<Realm>(w, p).cloned() else { return String::new() };
    if realm.fallen_at.is_some() {
        return format!("  {} fallen", realm.name);
    }
    let (led, cap) = commands::strength_led(w, p);
    let stock = get::<Treasury>(w, p).unwrap().0;
    let settlers = count::<Settler>(w, p, |_| true);
    let sites: Vec<String> = w
        .query::<(&Owner, &Site)>()
        .iter(w)
        .filter(|(o, _)| o.0 == p)
        .map(|(_, s)| format!("{:?}", s.kind))
        .collect();
    let mut kinds: BTreeMap<CompanyKind, usize> = BTreeMap::new();
    w.query::<(&Owner, &Company)>().iter(w).filter(|(o, _)| o.0 == p).for_each(|(_, c)| *kinds.entry(c.kind).or_default() += 1);
    let mut town: BTreeMap<BuildingKind, usize> = BTreeMap::new();
    w.query::<(&Owner, &Building)>()
        .iter(w)
        .filter(|(o, b)| o.0 == p && b.standing())
        .for_each(|(_, b)| *town.entry(b.kind).or_default() += 1);
    let raised: Vec<String> = w
        .query::<(&Owner, &Building, Option<&Raising>)>()
        .iter(w)
        .filter(|(o, b, r)| o.0 == p && (r.is_some() || b.level > 1) && b.kind != BuildingKind::Wall)
        .map(|(_, b, r)| format!("{:?}{}{}", b.kind, b.level, r.map(|r| format!("+{:.0}s", r.done)).unwrap_or_default()))
        .collect();
    let keep = w.query::<(&Owner, &Building)>().iter(w).filter(|(o, b)| o.0 == p && b.kind == BuildingKind::Keep).map(|(_, b)| b.level).max().unwrap_or(0);
    town.remove(&BuildingKind::Keep);
    let stock: Vec<String> = [Good::Wood, Good::Stone, Good::Grain, Good::Flour, Good::Food, Good::Gold, Good::Iron, Good::Arms].iter().map(|&g| stock.get(g).to_string()).collect();
    let hands = Calling::ALL.iter().map(|&c| count::<Settler>(w, p, |s| s.calling == c).to_string()).collect::<Vec<_>>().join("/");
    let policy = *get::<Policy>(w, p).unwrap();
    let mood = get::<Mood>(w, p).unwrap().0;
    let tally = *get::<Tally>(w, p).unwrap();
    let sore: Vec<String> = get::<Mind>(w, p)
        .map(|m| m.wits.town.refused.iter().map(|r| format!("{:?}", BuildingKind::from_u8(r.0).unwrap())).collect())
        .unwrap_or_default();
    format!(
        "  {} {:?}: {settlers} people ({hands}) mood {mood} {:?} {:?} keep {keep} | led {led:.1}/{cap} {} | cause {} | wood/stone/grain/flour/food/gold/iron/arms {} | {:?} | {} | {} | slain {} lost {}\n      \"{}\"",
        p,
        realm.faction,
        policy.ration,
        policy.tax,
        kinds.iter().map(|(k, n)| format!("{n} {k:?}")).collect::<Vec<_>>().join(", "),
        get::<Cause>(w, p).unwrap().left / 100,
        stock.join("/"),
        sites,
        town.iter().filter(|t| *t.1 > 0).map(|(k, n)| format!("{n}{k:?}")).collect::<Vec<_>>().join(" ") + &if sore.is_empty() { String::new() } else { format!(" no room for {}", sore.join(" ")) },
        raised.join(" "),
        tally.slain,
        tally.lost,
        bot::says(w, p).unwrap_or_default(),
    )
}

fn clock(tick: u64) -> String {
    format!("{:02}:{:02}", tick / 1200, tick / 20 % 60)
}

/// Plays a match so far and saves it, for the client to look at a town grown up.
fn keep(seed: u64, minutes: u64, file: &str) {
    let mut t = Table::set(seed, number("PLAYERS", 2) as u8, &digits("LEVELS"), &digits("PERSONAS"), number("SIDE", 2));
    while !t.over() && t.world().resource::<Tick>().0 < minutes * 1200 {
        step(t.world());
    }
    // Somebody has to sit before the screen; his steward goes on as before.
    let mut first = get_mut::<Realm>(t.world(), 1).expect("the first lord");
    (first.control, first.stewarded) = (Control::Human, true);
    std::fs::write(file, saladin_protocol::save::save(t.world())).expect("the file can be written");
    let seats: Vec<(i32, i32)> = t.world().resource::<Map>().seats().iter().map(|s| (s.keep.tx, s.keep.ty)).collect();
    println!("{}", serde_json::json!({ "seed": seed, "seats": seats }));
    for p in 1..=number("PLAYERS", 2) {
        let (tick, w) = (t.world().resource::<Tick>().0, t.world());
        let mut town: BTreeMap<String, i32> = BTreeMap::new();
        for (_, b) in w.query::<(&Owner, &Building)>().iter(w).filter(|(o, b)| o.0 == p && b.standing()) {
            *town.entry(format!("{:?}", b.kind)).or_default() += 1;
        }
        let dishes = get::<saladin_protocol::Table>(w, p).map_or(0, |table| table.dishes(tick));
        println!("{} {dishes} dishes {town:?}", row(w, p));
        let map = w.resource::<Map>().clone();
        let mut rough: Vec<String> = w
            .query::<(&Owner, &Building)>()
            .iter(w)
            .filter(|(o, b)| o.0 == p && b.kind == BuildingKind::Wall && !map.buildable(b.at))
            .map(|(_, b)| format!("{:?} {},{}", map.tile(b.at).cover, b.at.tx, b.at.ty))
            .collect();
        rough.sort();
        println!("   walls on rough ground: {}", rough.join("; "));
    }
}

fn tell(seed: u64, minutes: u64) {
    let players = number("PLAYERS", 2) as u8;
    let mut t = Table::set(seed, players, &digits("LEVELS"), &digits("PERSONAS"), number("SIDE", 2));
    let mut log = Log::default();
    for tick in 0..minutes * 1200 {
        step(t.world());
        log.watch(&mut t);
        if tick.is_multiple_of(50) {
            invariants::check(t.world()).iter().take(2).for_each(|e| println!("BROKEN at {}: {e}", clock(tick)));
        }
        if tick % (number("EVERY", 1) * 1200) == 1199 {
            println!("-- {} {}", clock(tick + 1), city(t.world()));
            (1..=u64::from(players)).for_each(|p| println!("{}", row(t.world(), p)));
        }
        let (who, from) = (number("WATCH", 0), number("FROM", 0));
        if who > 0 && tick >= from * 20 && tick % (number("STEP", 10) * 20) == 0 {
            field(t.world(), who);
        }
        if t.over() {
            break;
        }
    }
    let end = t.world().resource::<Tick>().0;
    println!("\nended at {}, winner {:?}, first blow {:?}", clock(end), t.world().resource::<Match>().winner, log.first_blow.map(clock));
    let mut lines: Vec<(u64, u64, String)> = Vec::new();
    for p in 1..=u64::from(players) {
        lines.extend(bot::story(t.world(), p).into_iter().map(|l| (l.tick, p, l.says)));
    }
    lines.sort_by_key(|l| (l.0, l.1));
    for (tick, p, says) in lines {
        println!("{} {p}: {says}", clock(tick));
    }
    println!("\nat sea: {:?}", log.sea);
    println!("plans begun/dropped/failed/won: {:?}", log.plans);
    let mut refused: Vec<_> = log.refused.into_iter().collect();
    refused.sort_by_key(|r| std::cmp::Reverse(r.1));
    println!("refused orders:");
    refused.iter().take(14).for_each(|(r, n)| println!("  {n:5} {r}"));
    cost_line(&t.world().resource::<Watch>().spent);
}

/// Seven bots, the same match over and over: the least time a tick took is what
/// the work costs, and the rest is what else the machine was doing.
fn cost(seed: u64, minutes: u64, rounds: u64) {
    let mut least: Vec<Duration> = Vec::new();
    for round in 0..rounds {
        let mut t = Table::set(seed, 7, &[2], &[0, 1, 2, 3], 2);
        for _ in 0..minutes * 1200 {
            step(t.world());
        }
        let spent = t.world().resource::<Watch>().spent.clone();
        cost_line(&spent);
        if round == 0 {
            (1..=7).for_each(|p| println!("{}", row(t.world(), p)));
            least = spent;
        } else {
            least.iter_mut().zip(spent).for_each(|(a, b)| *a = (*a).min(b));
        }
    }
    println!("least of {rounds}:");
    cost_line(&least);
}

fn cost_line(spent: &[Duration]) {
    let mut all: Vec<f64> = spent.iter().skip(200).map(|d| d.as_secs_f64() * 1000.0).collect();
    all.sort_by(f64::total_cmp);
    if all.is_empty() {
        return;
    }
    let at = |q: f64| all[((all.len() - 1) as f64 * q) as usize];
    println!(
        "bots per tick: mean {:.3} ms, median {:.3}, 99th {:.3}, 99.9th {:.3}, worst {:.3}",
        all.iter().sum::<f64>() / all.len() as f64,
        at(0.5),
        at(0.99),
        at(0.999),
        at(1.0)
    );
}

/// One match played out: who won, when, and the tallies of each side.
#[derive(Default)]
struct Result {
    winner: Option<u8>,
    ended: u64,
    first_blow: Option<u64>,
    /// By player: Cause left, companies lost, plans a minute, seconds a plan was kept.
    left: Vec<i32>,
    plans: Vec<[u32; 4]>,
    swaps: u32,
    idle: (u64, u64),
    /// By player: people and strength at ten and twenty minutes, minutes of
    /// holding the City, men slain and lost.
    growth: Vec<[u32; 7]>,
}

fn play(seed: u64, minutes: u64, levels: &[u8], personas: &[u8], side: u64) -> Result {
    let players = levels.len() as u8;
    let mut t = Table::set(seed, players, levels, personas, side);
    let mut log = Log::default();
    let mut out = Result::default();
    let mut last: BTreeMap<u64, (Goal, u64, Option<Goal>)> = BTreeMap::new();
    out.growth = vec![[0; 7]; usize::from(players)];
    while !t.over() && t.world().resource::<Tick>().0 < minutes * 1200 {
        step(t.world());
        log.watch(&mut t);
        let tick = t.world().resource::<Tick>().0;
        for p in 1..=u64::from(players) {
            let g = &mut out.growth[p as usize - 1];
            if let Some(n) = [12_000, 24_000].iter().position(|&at| at == tick) {
                g[n] = count::<Settler>(t.world(), p, |_| true) as u32;
                g[n + 2] = commands::strength_led(t.world(), p).0.to_num::<f32>().round() as u32;
            }
            if tick.is_multiple_of(1200) {
                g[4] += count::<Site>(t.world(), p, |s| s.kind == SiteKind::City) as u32;
                let tally = get::<Tally>(t.world(), p).copied().unwrap_or_default();
                (g[5], g[6]) = (tally.slain, tally.lost);
            }
        }
        if tick.is_multiple_of(100) && tick > 180 * 20 {
            for p in 1..=u64::from(players) {
                idleness(t.world(), p, &mut out.idle);
                let Some(now) = get::<Mind>(t.world(), p).and_then(|m| m.plan.as_ref()).map(|p| (p.goal, p.made)) else { continue };
                let was = last.get(&p).copied();
                if was.is_none_or(|w| w.1 != now.1) {
                    // Back to what it had just left, within a minute: dithering.
                    out.swaps += u32::from(was.is_some_and(|w| w.2 == Some(now.0) && w.0 != now.0 && now.1 - w.1 < 1200));
                    last.insert(p, (now.0, now.1, was.map(|w| w.0)));
                }
            }
        }
    }
    out.winner = t.world().resource::<Match>().winner;
    out.ended = t.world().resource::<Tick>().0;
    out.first_blow = log.first_blow;
    for p in 1..=u64::from(players) {
        out.left.push(get::<Cause>(t.world(), p).map_or(0, |c| if c.left > 0 { c.left / 100 } else { 0 }));
        out.plans.push(log.plans.get(&p).copied().unwrap_or_default());
    }
    out
}

/// Companies that nobody has given anything to do.
fn idleness(w: &mut World, p: u64, out: &mut (u64, u64)) {
    let ids: Vec<u64> = w
        .query::<(&GameId, &Owner, &Company)>()
        .iter(w)
        .filter(|(_, o, _)| o.0 == p)
        .map(|(id, ..)| id.0)
        .collect();
    let Some(mind) = get::<Mind>(w, p) else { return };
    let post = |id: u64| mind.wits.duties.iter().find(|d| d.company == id).map(|d| d.post);
    for id in ids {
        out.1 += 1;
        out.0 += u64::from(post(id).is_none());
    }
}

/// Which players share dry land, and with which places worth having.
fn lands(seeds: u64) {
    for n in 0..seeds {
        let seed = 11 + n * 7;
        let theatre = Theatre::ALL[number("THEATRE", 3) as usize % Theatre::ALL.len()];
        let map = GameMap::generate(MapSpec { seed, theatre, players: number("PLAYERS", 2) as u8 });
        let of = |t: Tile| map.nearest_open(Domain::Land, t.centre(), 12).and_then(|p| map.region(Domain::Land, p));
        let seats: Vec<_> = map.seats().iter().map(|s| of(s.keep)).collect();
        let sites: Vec<_> = map.plan().sites.iter().map(|s| (s.kind, of(s.at))).collect();
        println!("seed {seed} {theatre:?}: seats {seats:?} sites {sites:?}");
        for s in map.seats() {
            let near = |r: i32, is: &dyn Fn(Tile) -> bool| (-r..=r).flat_map(|y| (-r..=r).map(move |x| s.keep.step(x, y))).filter(|&t| is(t)).count();
            let first = (1..60).find(|&r| near(r, &|t| map.is_fresh_water(t)) > 0);
            let soil = |t: Tile| map.buildable(t) && map.tile(t).soil >= farming::WHEAT.poorest;
            let mut banks: BTreeMap<String, i32> = BTreeMap::new();
            let wheel = |t: Tile| {
                let bank = placement::border(BuildingKind::Noria, t, 0).iter().any(|&r| map.is_fresh_water(r));
                let bad = placement::covered(BuildingKind::Noria, t, 0).find(|&r| !map.buildable(r) && !placement::is_bank(&map, r));
                bank.then(|| bad.map_or("free".into(), |r| format!("{:?}", map.tile(r).cover)))
            };
            (-24..=24).flat_map(|y| (-24..=24).map(move |x| s.keep.step(x, y))).filter_map(wheel).for_each(|w| *banks.entry(w).or_default() += 1);
            println!("   wheels {banks:?}");
            println!("   fresh water {first:?} tiles off, {} of it within 24; soil {} within 24, sea {}", near(24, &|t| map.is_fresh_water(t)), near(24, &soil), near(24, &|t| map.is_water(t) && !map.is_fresh_water(t)));
        }
    }
}

/// How far every lord's walls have come, told every five minutes.
fn castles(matches: u64, minutes: u64) {
    let done = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= matches {
                        break;
                    }
                    let mut t = Table::set(11 + n * 7, 4, &digits("LEVELS"), &digits("PERSONAS"), number("SIDE", 2));
                    let mut told = BTreeMap::<u64, String>::new();
                    let mut sallies = std::collections::BTreeSet::<(u64, u64, u64)>::new();
                    while !t.over() && t.world().resource::<Tick>().0 < minutes * 1200 {
                        step(t.world());
                        let w = t.world();
                        let tick = w.resource::<Tick>().0;
                        sallies.extend(w.query::<(&Owner, &Passage)>().iter(w).filter(|(_, p)| !p.inward).map(|(o, p)| (o.0, p.began, p.company)));
                        if !tick.is_multiple_of(6000) {
                            continue;
                        }
                        let mut up = BTreeMap::<(u64, BuildingKind), usize>::new();
                        let mut high = BTreeMap::<u64, usize>::new();
                        w.query::<(&Owner, &Building)>().iter(w).filter(|(_, b)| b.kind == BuildingKind::Wall && b.level > 1).for_each(|(o, _)| *high.entry(o.0).or_default() += 1);
                        for (o, b) in w.query::<(&Owner, &Building)>().iter(w).filter(|(_, b)| b.standing()) {
                            *up.entry((o.0, b.kind)).or_default() += 1;
                        }
                        for p in 1..=4 {
                            let hole = leak(w, p);
                            if let Some(t) = hole.filter(|_| tick >= 25 * 1200) {
                                eprintln!("seed {} lord {p} at {},{}\n{}", 11 + n * 7, t.tx, t.ty, ground(w, t));
                            }
                            let open = hole.map_or("SHUT".into(), |t| format!("open at {},{}", t.tx, t.ty));
                            let Some(m) = get::<Mind>(w, p) else { continue };
                            let of = |kind| up.get(&(p, kind)).copied().unwrap_or(0);
                            let plan = &m.wits.town;
                            told.entry(p).or_default().push_str(&format!(
                                "\n      {:>2} min: laid {} ring {} drawn {} snags {} | gates {} walls {} high {} towers {} ports {} sallies {} | {open} | stone {} camps {} {:?}",
                                tick / 1200, plan.laid, !plan.line.is_empty(), plan.drawn, plan.snags.len(),
                                of(BuildingKind::Gatehouse), of(BuildingKind::Wall), high.get(&p).copied().unwrap_or(0), of(BuildingKind::Tower) + of(BuildingKind::GreatTower),
                                of(BuildingKind::Postern), sallies.iter().filter(|s| s.0 == p).count(),
                                get::<Treasury>(w, p).map_or(0, |s| s.0.get(Good::Stone)), of(BuildingKind::Camp), m.wits.persona,
                            ));
                        }
                    }
                    let lines: String = told.iter().map(|(p, l)| format!("\n   {p}{l}")).collect();
                    done.lock().unwrap().push((n, format!("seed {}{lines}", 11 + n * 7)));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort();
    done.iter().for_each(|(_, l)| println!("{l}"));
}

/// The land about a tile: `.` ground, `~` none, `d` a deposit, `#` wall, `T`
/// tower, `G` gate, `h` any other piece, `K` a Keep, `X` the tile itself.
fn ground(w: &mut World, at: Tile) -> String {
    let taken: Vec<Tile> = w.query::<&Node>().iter(w).map(|n| Tile::under(n.at)).collect();
    let (map, works) = (w.resource::<Map>(), w.resource::<Works>());
    let look = |t: Tile| match works.cell(t).map(|c| c.kind) {
        _ if t == at => 'X',
        Some(BuildingKind::Wall | BuildingKind::Stair) => '#',
        Some(BuildingKind::Tower | BuildingKind::GreatTower) => 'T',
        Some(BuildingKind::Gatehouse) => 'G',
        Some(BuildingKind::Keep) => 'K',
        Some(BuildingKind::Ditch | BuildingKind::Road | BuildingKind::Stakes) => ',',
        Some(_) => 'h',
        None if taken.contains(&t) => 'd',
        None if map.passable(Domain::Land, t) => '.',
        None => '~',
    };
    (-22..=22).map(|y| (-34..=34).map(|x| look(at.step(x, y))).collect::<String>() + "\n").collect()
}

/// Whether an enemy can walk to the Keep of `p` without breaking anything, and
/// the narrowest place he does it through.
fn leak(w: &mut World, p: u64) -> Option<Tile> {
    let team = get::<Realm>(w, p)?.team;
    let seat = w.query::<(&Owner, &Building)>().iter(w).find(|(o, b)| o.0 == p && b.kind == BuildingKind::Keep).map(|(_, b)| b.centre())?;
    let (map, works) = (w.resource::<Map>(), w.resource::<Works>());
    let way = |t: Tile| {
        map.passable(Domain::Land, t)
            && works.cell(t).is_none_or(|c| {
                let shut = c.state == BuildState::Standing && matches!(c.footing(), structures::Footing::Walkway(_) | structures::Footing::Climb(_) | structures::Footing::Gate(_));
                c.team != team || !shut
            })
    };
    let middle = Tile::under(seat);
    let mut from = std::collections::HashMap::from([(middle, middle)]);
    let mut edge = std::collections::VecDeque::from([middle]);
    let ours = |t: Tile| works.cell(t).is_some_and(|c| c.team == team && matches!(c.kind, BuildingKind::Wall | BuildingKind::Tower | BuildingKind::Gatehouse));
    while let Some(t) = edge.pop_front() {
        if dist(t.centre(), seat) > 40 {
            let mut at = t;
            while from[&at] != at {
                let near = (-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y))).filter(|&(x, y)| ours(at.step(x, y))).count();
                if near > 0 {
                    return Some(at);
                }
                at = from[&at];
            }
            return Some(t);
        }
        for next in [t.step(1, 0), t.step(-1, 0), t.step(0, 1), t.step(0, -1)] {
            if !from.contains_key(&next) && (way(next) || dist(next.centre(), seat) < 5) {
                from.insert(next, t);
                edge.push_back(next);
            }
        }
    }
    None
}

/// Six matches at a time. Each pairing is played from both seats.
fn duel(seeds: u64, minutes: u64) {
    let pairs = match digits("LEVELS")[..] {
        [a, b] => vec![(a, b)],
        _ => vec![(2, 0), (2, 1), (1, 0)],
    };
    let mut jobs = Vec::new();
    for &(a, b) in &pairs {
        for n in 0..seeds {
            // The same people on both sides, so that only the commanders differ.
            jobs.push((a, b, 11 + n * 7, (n + n / 4) % 2 == 1, ((n / 2) % 4) as u8, number("SIDE", (n / 2 + n / 8) % 2)));
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(&(a, b, seed, swap, persona, side)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let levels = if swap { [b, a] } else { [a, b] };
                    let r = play(seed, minutes, &levels, &[persona, persona], side);
                    let strong = usize::from(swap);
                    let (us, them) = (r.left[strong], r.left[1 - strong]);
                    let won = r.winner.map(|w| usize::from(w) == strong);
                    println!(
                        "{a} v {b} seed {seed:3} {} {:?}: {} at {}, cause {us} to {them}, blow {}, plans {:?} swaps {} idle {}% | {:?} to {:?}",
                        ["Crusader", "Ayyubid", "against"][side.min(2) as usize],
                        Persona::from_u8(persona).unwrap(),
                        match won { Some(true) => "won ", Some(false) => "LOST", None => "open" },
                        clock(r.ended),
                        r.first_blow.map_or("-".into(), clock),
                        r.plans,
                        r.swaps,
                        r.idle.0 * 100 / r.idle.1.max(1),
                        r.growth[strong],
                        r.growth[1 - strong],
                    );
                    done.lock().unwrap().push((a, b, won.unwrap_or(us > them), won.is_some(), r, strong));
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    for (a, b) in pairs {
        let of: Vec<_> = done.iter().filter(|d| (d.0, d.1) == (a, b)).collect();
        if of.is_empty() {
            continue;
        }
        let ended = of.iter().filter(|d| d.3).count();
        let mut mins: Vec<u64> = of.iter().filter(|d| d.3).map(|d| d.4.ended / 1200).collect();
        mins.sort_unstable();
        let plans: u32 = of.iter().map(|d| d.4.plans.iter().map(|p| p[0]).sum::<u32>()).sum();
        let ticks: u64 = of.iter().map(|d| d.4.ended * 2).sum();
        println!(
            "level {a} beat {b} in {} of {} ({ended} ended, median minute {:?}); a plan lasts {} s; {} swaps back a match",
            of.iter().filter(|d| d.2).count(),
            of.len(),
            mins.get(mins.len() / 2),
            ticks / 20 / u64::from(plans.max(1)),
            of.iter().map(|d| d.4.swaps).sum::<u32>() / of.len() as u32,
        );
        let mean = |other: usize, n: usize| of.iter().map(|d| d.4.growth[d.5 ^ other][n]).sum::<u32>() as f32 / of.len() as f32;
        for (n, what) in ["people at 10", "people at 20", "strength at 10", "strength at 20", "minutes of the City", "slain", "lost"].iter().enumerate() {
            println!("    {what}: {:.1} to {:.1}", mean(0, n), mean(1, n));
        }
    }
}

/// How whole matches end, and what each player's Cause went on.
fn ends(matches: u64, minutes: u64) {
    let players = number("PLAYERS", 4) as u8;
    let next = std::sync::atomic::AtomicU64::new(0);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= matches {
                        break;
                    }
                    let mut t = Table::set(11 + n * 7, players, &digits("LEVELS"), &digits("PERSONAS"), number("SIDE", 2));
                    let (mut blow, mut holders, mut razed) = (None, BTreeMap::<u64, u64>::new(), 0);
                    let (mut loose, mut stuck, mut stormed) = (Loose::default(), Stuck::default(), Vec::new());
                    let mut hallowed: Vec<String> = Vec::new();
                    let (mut taken, mut rode) = (Vec::new(), BTreeMap::<u64, (V2, u64)>::new());
                    let mut homes = BTreeMap::<u64, V2>::new();
                    let (mut shut, mut lain) = (BTreeMap::<u64, u64>::new(), Vec::<String>::new());
                    while !t.over() && t.world().resource::<Tick>().0 < minutes * 1200 {
                        step(t.world());
                        let w = t.world();
                        let tick = w.resource::<Tick>().0;
                        for e in &w.resource::<Chronicle>().0 {
                            match e {
                                Event::Fell { .. } => blow = blow.or(Some(tick)),
                                Event::Razed { .. } => razed += 1,
                                Event::Hallowed { owner, stage, .. } => hallowed.push(format!("{owner}/{stage} {}", clock(tick))),
                                _ => {}
                            }
                        }
                        for p in 1..=u64::from(players) {
                            let since = get::<Cause>(w, p).map_or(0, |c| c.besieged);
                            let was = shut.insert(p, since).unwrap_or(0);
                            if was != 0 && since == 0 {
                                let why = (1..=u64::from(players))
                                    .filter(|&b| b != p)
                                    .filter_map(|b| Some((b, get::<Mind>(w, b)?.journal.iter().rev().take(3).map(|t| format!("{:?} {:?} {:?} {:?} at {}", t.goal, t.method, t.turn, t.reason, clock(t.tick))).collect::<Vec<_>>())))
                                    .map(|(b, t)| format!("\n        {b}: {}", t.join(" < ")))
                                    .collect::<String>();
                                lain.push(format!("\n    beset {p} for {} s until {}{why}", (tick - was) / 20, clock(tick)));
                            }
                        }
                        for (o, m) in w.query::<(&GameId, &Mind)>().iter(w).filter(|_| tick.is_multiple_of(10)) {
                            for t in m.journal.iter().filter(|t| t.goal == Goal::Besiege && t.tick + 10 > tick && t.tick <= tick) {
                                let why = format!("{:?}", t.reason);
                                let why = why.split([' ', '{']).next().unwrap_or_default();
                                let step = m.plan.as_ref().and_then(|p| p.steps.get(usize::from(p.at))).map(|s| format!("{:?}", s.step));
                                let step = step.as_deref().unwrap_or("-").split(' ').next().unwrap_or_default();
                                let of = m.plan.as_ref().map(|p| format!("{:?} against {} {}", p.spot, p.against, p.steps.iter().map(|s| format!("{:?}", s.step).split(' ').next().unwrap_or_default().to_string()).collect::<Vec<_>>().join(">")));
                                println!("SIEGE {:?} {:?} {why} at {step} by {} | seed {} {} {}", t.method, t.turn, o.0, 11 + n * 7, clock(tick), of.unwrap_or_default());
                            }
                        }
                        loose.look(w, u64::from(players));
                        stuck.look(w, u64::from(players));
                        if tick == 1 {
                            homes = w.query::<(&Owner, &Building)>().iter(w).filter(|(_, b)| b.kind == BuildingKind::Keep).map(|(o, b)| (o.0, b.centre())).collect();
                        }
                        taken.extend(w.resource::<Chronicle>().0.iter().filter_map(|e| match *e {
                            Event::CommanderDown { player, by } => {
                                let (at, with) = *rode.get(&player)?;
                                let seat = homes.get(&player).copied()?;
                                let with = get::<Company>(w, with).map_or("alone".into(), |c| format!("{:?}", c.kind));
                                Some(format!("{player} by {by} at {} {with} {:.0} from home", clock(tick), dist(at, seat)))
                            }
                            _ => None,
                        }));
                        rode = w.query::<(&Owner, &Body, &Commander)>().iter(w).map(|(o, b, c)| (o.0, (b.pos, c.with))).collect();
                        let laid: Vec<(u64, u64)> = w
                            .query::<(&GameId, &Mind)>()
                            .iter(w)
                            .filter_map(|(o, m)| m.plan.as_ref().filter(|p| p.goal == Goal::Besiege && p.at > 0).map(|p| (o.0, p.against)))
                            .collect();
                        for pair in laid.into_iter().filter(|_| tick.is_multiple_of(20)) {
                            if !stormed.contains(&pair) {
                                stormed.push(pair);
                            }
                        }
                        if tick.is_multiple_of(1200) {
                            let city = w.query::<(&Owner, &Site)>().iter(w).find(|(_, s)| s.kind == SiteKind::City).map(|(o, _)| o.0);
                            *holders.entry(city.unwrap_or(0)).or_default() += 1;
                        }
                    }
                    let w = t.world();
                    let (ended, winner) = (w.resource::<Tick>().0, w.resource::<Match>().winner);
                    let over = w.resource::<Match>().phase == Phase::Over;
                    let mut told = format!(
                        "seed {} {} at {}, winner {winner:?}, first blood {}, {razed} pieces razed, sieges {stormed:?}, minutes of the City by holder {holders:?}, towns standing about {:?}\n    commanders taken: {}\n    great works: {}",
                        11 + n * 7,
                        if over { "ended" } else { "OPEN" },
                        clock(ended),
                        blow.map_or("-".into(), clock),
                        loose.spells,
                        taken.join("; "),
                        hallowed.join("; "),
                    );
                    for p in 1..=u64::from(players) {
                        let (c, r) = (get::<Cause>(w, p).unwrap(), get::<Realm>(w, p).unwrap());
                        let paid: Vec<String> = Toll::ALL.iter().filter(|t| c.tolls[**t as usize] > 0).map(|t| format!("{t:?} {}", c.tolls[*t as usize] / 10)).collect();
                        told += &format!("\n    {p}: Cause {} fallen {} taken {} times | {}", c.left / 10, r.fallen_at.map_or("-".into(), clock), get::<Tally>(w, p).map_or(0, |t| t.captured), paid.join(", "));
                    }
                    told.extend(stuck.spells.iter().map(|s| format!("\n    stuck: {s}")));
                    told.extend(lain);
                    println!("{told}");
                    done.lock().unwrap().push((over, ended));
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    let mut at: Vec<u64> = done.iter().filter(|d| d.0).map(|d| d.1).collect();
    at.sort_unstable();
    println!("{} of {} ended, median {}", at.len(), done.len(), at.get(at.len() / 2).map_or("-".into(), |t| clock(*t)));
}

/// Towns where more than half the people had nothing to do for a whole minute.
#[derive(Default)]
struct Loose {
    since: BTreeMap<u64, u64>,
    /// Player, when it began and how many of how many stood about at the end.
    spells: Vec<(u64, String, usize, usize)>,
}

impl Loose {
    fn look(&mut self, w: &mut World, players: u64) {
        let tick = w.resource::<Tick>().0;
        if !tick.is_multiple_of(100) {
            return;
        }
        for p in 1..=players {
            let town = count::<Settler>(w, p, |_| true);
            let idle = count::<Settler>(w, p, |s| s.errand == Errand::Idle);
            if get::<Mind>(w, p).is_none() || town < 4 || idle * 2 <= town {
                self.since.remove(&p);
                continue;
            }
            let since = *self.since.entry(p).or_insert(tick);
            if tick - since == 1200 {
                self.spells.push((p, clock(since), idle, town));
            }
        }
    }
}

/// How two seats of different sides compare while a match runs: the first side of
/// `Faction` less the second, averaged over many matches.
fn gap(matches: u64, minutes: u64) {
    let next = std::sync::atomic::AtomicU64::new(0);
    let done = std::sync::Mutex::new(Vec::<(u64, [f64; 15])>::new());
    std::thread::scope(|s| {
        for _ in 0..number("THREADS", 16) {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= matches * 2 {
                        break;
                    }
                    let mut t = Table::set(11 + n / 2 * 7, 2, &digits("LEVELS"), &digits("PERSONAS"), 2 + n % 2);
                    let mut held = [0.0; 2];
                    while !t.over() && t.world().resource::<Tick>().0 < minutes * 1200 {
                        step(t.world());
                        let w = t.world();
                        let tick = w.resource::<Tick>().0;
                        if tick.is_multiple_of(200) {
                            let city = w.query::<(&Owner, &Site)>().iter(w).find(|(_, s)| s.kind == SiteKind::City).map(|(o, _)| o.0);
                            if let Some(p @ 1..=2) = city {
                                held[p as usize - 1] += 1.0 / 6.0;
                            }
                        }
                        if !tick.is_multiple_of(5 * 1200) {
                            continue;
                        }
                        let mut of = [[0.0; 15]; 2];
                        for p in 1..=2u64 {
                            let side = get::<Realm>(w, p).unwrap().faction as usize;
                            let (led, cap) = commands::strength_led(w, p);
                            let tally = get::<Tally>(w, p).unwrap();
                            let (slain, lost) = (f64::from(tally.slain), f64::from(tally.lost));
                            let cause = get::<Cause>(w, p).unwrap();
                            let left = f64::from(cause.left) / 10.0;
                            let tolls = cause.tolls.map(|t| f64::from(t) / 10.0);
                            let people = count::<Settler>(w, p, |_| true) as f64;
                            let own = [left, people, led.to_num(), cap.to_num(), held[p as usize - 1], slain, lost];
                            of[side][..7].copy_from_slice(&own);
                            of[side][7..].copy_from_slice(&tolls);
                        }
                        done.lock().unwrap().push((tick / 1200, std::array::from_fn(|i| of[0][i] - of[1][i])));
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    println!("{:?} less {:?}: mean gap and its error", Faction::ALL[0], Faction::ALL[1]);
    for minute in (5..=minutes).step_by(5) {
        let of: Vec<_> = done.iter().filter(|d| d.0 == minute).map(|d| d.1).collect();
        let n = of.len() as f64;
        let line: Vec<String> = ["cause", "people", "led", "cap", "city", "slain", "lost", "tolls: city", "country", "open", "dead", "companies", "commander", "keep", "great"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mean = of.iter().map(|v| v[i]).sum::<f64>() / n;
                let spread = (of.iter().map(|v| (v[i] - mean).powi(2)).sum::<f64>() / n / n).sqrt();
                format!("{name} {mean:+.1}~{spread:.1}")
            })
            .collect();
        println!("minute {minute:2}, {n} matches: {}", line.join("  "));
    }
}

/// Hosts that stood still far from where their plan takes them.
#[derive(Default)]
struct Stuck {
    since: BTreeMap<u64, (u64, V2)>,
    spells: Vec<String>,
}

impl Stuck {
    fn look(&mut self, w: &mut World, players: u64) {
        let tick = w.resource::<Tick>().0;
        if !tick.is_multiple_of(100) {
            return;
        }
        for p in 1..=players {
            let plan = get::<Mind>(w, p).and_then(|m| m.plan.clone()).filter(|p| {
                matches!(p.goal, Goal::Claim | Goal::Besiege | Goal::Meet | Goal::Relieve) && p.method != saladin_sim::mind::Method::Stand
            });
            let sent: Vec<u64> = get::<Mind>(w, p)
                .map(|m| m.wits.duties.iter().filter(|d| d.post == saladin_sim::mind::Post::Host).map(|d| d.company).collect())
                .unwrap_or_default();
            let aboard: Vec<u64> = w.query::<(&Member, &Housed)>().iter(w).map(|(m, _)| m.0).collect();
            let at: Vec<(i32, V2)> = w
                .query::<(&GameId, &Route, &Men)>()
                .iter(w)
                .filter(|(id, ..)| sent.contains(&id.0) && !aboard.contains(&id.0))
                .map(|(_, r, m)| (m.iter().count() as i32, r.anchor))
                .collect();
            let men: i32 = at.iter().map(|a| a.0).sum();
            let body = at.iter().max_by_key(|a| at.iter().filter(|b| dist(a.1, b.1) < 20).map(|b| b.0).sum::<i32>()).map(|a| a.1);
            let (Some(plan), Some(body)) = (plan, body.filter(|_| men > 0)) else {
                self.since.remove(&p);
                continue;
            };
            let held = *self.since.entry(p).or_insert((tick, body));
            if dist(held.1, body) > 6 || dist(body, plan.place.centre()) < 40 {
                self.since.insert(p, (tick, body));
            } else if tick - held.0 == 1600 {
                let t = |v: V2| format!("{},{}", v.x.to_num::<i32>(), v.y.to_num::<i32>());
                self.spells.push(format!(
                    "{p} from {} at {}: {:?} {:?} at {}, step {:?}",
                    clock(held.0), t(body), plan.goal, plan.spot, t(plan.place.centre()), plan.step().map(|s| s.step)
                ));
            }
        }
    }
}

fn city(w: &mut World) -> String {
    let city = w.query::<(&Owner, &Site)>().iter(w).find(|(_, s)| s.kind == SiteKind::City).map(|(o, s)| (o.0, *s));
    let Some((owner, s)) = city else { return String::new() };
    let near = |w: &mut World, p: u64| {
        let ids: Vec<(u64, V2)> = w.query::<(&Owner, &Company, &Route)>().iter(w).map(|(o, _, r)| (o.0, r.anchor)).collect();
        ids.iter().filter(|(o, at)| *o == p && dist(*at, s.at.centre()) <= fx!("16")).count()
    };
    let (a, b) = (near(w, 1), near(w, 2));
    let camps: Vec<String> = w
        .query::<(&Owner, &Building, Option<&Raising>)>()
        .iter(w)
        .filter(|(_, b, _)| b.kind == BuildingKind::Camp)
        .map(|(o, b, r)| {
            let paid = r.map(|r| format!("? {}w {}s {:.0}", r.paid.get(Good::Wood), r.paid.get(Good::Stone), r.done));
            format!("{} at {},{}{}", o.0, b.at.tx, b.at.ty, paid.unwrap_or_default())
        })
        .collect();
    format!("City of {owner}{}, claimed by {}, companies there {a} and {b}, camps {camps:?}", if s.linked { "" } else { " cut off" }, s.claimant)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |n: usize, or: u64| args.get(n).and_then(|a| a.parse().ok()).unwrap_or(or);
    match args.first().map(String::as_str) {
        Some("cost") => cost(arg(1, 4), arg(2, 20), arg(3, 3)),
        Some("ends") => ends(arg(1, 8), arg(2, 45)),
        Some("gap") => gap(arg(1, 32), arg(2, 20)),
        Some("keep") => keep(arg(1, 4), arg(2, 25), args.get(3).expect("keep <seed> <minutes> <file>")),
        Some("castles") => castles(arg(1, 8), arg(2, 30)),
        Some("lands") => lands(arg(1, 8)),
        Some("duel") => duel(arg(1, 4), arg(2, 40)),
        _ => tell(arg(1, 4), arg(2, 20)),
    }
}

/// Where every company of a player is, what it was told and by whom.
fn field(w: &mut World, p: u64) {
    let tick = w.resource::<Tick>().0;
    let step = get::<Mind>(w, p).and_then(|m| m.plan.as_ref()?.step().map(|s| format!("{:?}", s.step)));
    let leg = get::<Mind>(w, p).and_then(|m| m.wits.leg);
    println!("{} {p} {}  [{}] by {leg:?}", clock(tick), bot::says(w, p).unwrap_or_default(), step.unwrap_or_default());
    let mut ids: Vec<u64> = w.query::<(&GameId, &Owner, &Company)>().iter(w).filter(|(_, o, _)| o.0 == p).map(|(i, ..)| i.0).collect();
    ids.sort_unstable();
    for id in ids {
        let (c, o, r) = (get::<Company>(w, id).unwrap(), get::<Orders>(w, id).unwrap(), get::<Route>(w, id).unwrap());
        let (n, s) = (get::<Nerve>(w, id).unwrap(), get::<Supply>(w, id).unwrap());
        let post = get::<Mind>(w, p).and_then(|m| m.wits.duties.iter().find(|d| d.company == id).map(|d| (d.post, format!("{},{}", d.at.x.to_num::<i32>(), d.at.y.to_num::<i32>()), d.since)));
        let t = |v: V2| format!("{},{}", v.x.to_num::<i32>(), v.y.to_num::<i32>());
        let anchor = r.anchor;
        let men = commands::men_of(w, id);
        if number("MEN", 0) == id {
            let at: Vec<String> = men.iter().filter_map(|m| w.get::<Body>(m.1)).map(|b| format!("{:.1},{:.1} {:?}", b.pos.x, b.pos.y, b.layer)).collect();
            let way: Vec<String> = r.points.iter().map(|p| format!("{:.1},{:.1}", p.at.x, p.at.y)).collect();
            println!("      standard {:.1},{:.1} arrived {} short {} next {} of {way:?}\n      men {at:?}", anchor.x, anchor.y, r.arrived, r.short, r.next);
            let map = w.resource::<Map>().clone();
            let works = w.resource::<saladin_protocol::works::Works>();
            let home = Tile::under(anchor);
            for dy in -16..=24 {
                let row: String = (-24..=24).map(|dx| home.step(dx, dy)).map(|t| match works.cell(t) {
                    Some(c) => format!("{:?}", c.kind).chars().next().unwrap_or('?'),
                    None if map.passable(Domain::Land, t) => '.',
                    None if map.passable(Domain::Sea, t) => '~',
                    None => '^',
                }).collect();
                println!("      {row}");
            }
        }
        let what = |id: u64| match (get::<Building>(w, id), get::<Company>(w, id), get::<Site>(w, id)) {
            _ if id == 0 => String::from("nothing"),
            (Some(b), ..) => format!("{:?} {id}", b.kind),
            (_, Some(c), _) => format!("{:?} {id}", c.kind),
            (.., Some(s)) => format!("{:?} {id}", s.kind),
            _ => format!("what is gone {id}"),
        };
        let last = men.iter().filter_map(|m| Some(dist(w.get::<Body>(m.1)?.pos, anchor))).max().unwrap_or_default();
        println!(
            "      {id} {:?} {} men (last {last:.0} off) at {} {:?}->{} on {} q{} nerve {} {}thirst {} fed {:.1} {post:?}",
            c.kind,
            men.len(),
            t(r.anchor),
            o.now.task,
            t(o.now.at),
            what(o.now.subject),
            o.queue.len(),
            n.now.to_num::<i32>(),
            if n.broken { "BROKEN " } else { "" },
            s.thirst.to_num::<i32>(),
            s.fed
        );
    }
}
