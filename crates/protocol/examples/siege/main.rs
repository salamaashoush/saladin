//! Four castles, each attacked seven ways, played out by scripted captains.
//!
//! ```text
//! cargo run --release -p saladin-protocol --example siege -- [seeds] [castle] [approach] [-v]
//! ```
//! Prints how often each way won against a castellan who stays in and one who comes
//! out, how long it took to get in and to decide, and what it cost.
//! The besieger eats from a larder of 1000 and drinks what the country gives, as far
//! from home as the map puts him. `camp` lets him plant a Camp first, at its price.
//! `-v` tells the siege of that number, twenty seconds at a time. `cost` instead times the castle, the
//! besieger's work and sight with eight players of two hundred men at close walls.

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::setup::{raise_company, raise_piece};
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

/// Food the besieger sets out with.
const LARDER: i32 = 1000;
const LIMIT: u64 = 12 * 60 * TICKS_PER_SECOND;
/// A hungry garrison gives in after this long, until supply decides it.
const HUNGER: u64 = 4 * 60 * TICKS_PER_SECOND;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Castle {
    Bare,
    Thick,
    Gatehouse,
    Concentric,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Approach {
    Ram,
    Bombard,
    Sap,
    Escalade,
    Fire,
    Starve,
    /// Stones for the towers, a ram for the gate, ladders to draw the garrison off.
    Combined,
}

const CASTLES: [Castle; 4] = [Castle::Bare, Castle::Thick, Castle::Gatehouse, Castle::Concentric];
const APPROACHES: [Approach; 7] = [
    Approach::Ram,
    Approach::Bombard,
    Approach::Sap,
    Approach::Escalade,
    Approach::Fire,
    Approach::Starve,
    Approach::Combined,
];

struct Siegeworks {
    app: App,
    castle: Castle,
    approach: Approach,
    seed: u64,
    tools: Vec<u64>,
    foot: Vec<u64>,
    bows: Vec<u64>,
    guard: Vec<u64>,
    walls: Vec<u64>,
    keep: Tile,
    /// What each side has spent, the Keep and the town left out.
    worth: [i32; 2],
    /// Looks at the besieger's companies, and those that found one in want.
    looks: [u32; 2],
    astar: AStar,
    target: u64,
    breached: Option<u64>,
    /// The captain has given the word.
    storming: bool,
    /// And the word to go in.
    rushing: bool,
}

struct Outcome {
    won: bool,
    breached: Option<u64>,
    ended: u64,
    lost: [u32; 2],
    worth: [i32; 2],
    eaten: i32,
    /// Hundredths of the siege that some company of his went hungry or dry.
    short: u32,
}

/// A seat of a planned world with room for a castle and for the camp before it.
#[derive(Clone)]
struct Ground {
    map: Arc<GameMap>,
    slot: usize,
    keep: Tile,
}

impl Ground {
    /// Nine tiles in ten can be built on round the Keep, and an army has open
    /// country to the south of it.
    fn suits(&self) -> bool {
        let (keep, map) = (self.keep, &self.map);
        let share = |x: i32, from: i32, to: i32, fits: &dyn Fn(Tile) -> bool| {
            let all: Vec<Tile> = (from..=to).flat_map(|dy| (-x..=x).map(move |dx| keep.step(dx, dy))).collect();
            all.iter().filter(|&&at| fits(at)).count() * 100 / all.len()
        };
        let camp = keep.step(0, 34).centre();
        share(14, -14, 14, &|at| map.contains(at) && map.buildable(at)) >= 90
            && share(16, 14, 38, &|at| map.contains(at) && map.passable(Domain::Land, at)) >= 85
            && map.connected(Domain::Land, keep.centre(), camp)
    }
}

impl Ground {
    /// Whether every castle built here has its gate and no other way in.
    fn closes(&self) -> bool {
        CASTLES.iter().all(|&castle| {
            let mut s = Siegeworks::begin(self, castle, Approach::Escalade, 0);
            let gated = s.app.world_mut().query::<&Gate>().iter(s.app.world()).count() > 0;
            gated && !s.way_in()
        })
    }
}

/// The first `many` seats that suit, over the seeds and the theatres in turn.
fn grounds(many: usize) -> Vec<Ground> {
    let (mut found, mut looked) = (Vec::new(), 0);
    for seed in (0..).step_by(6) {
        let maps: Vec<GameMap> = std::thread::scope(|s| {
            let of = |seed: u64| {
                let theatre = Theatre::ALL[seed as usize % Theatre::ALL.len()];
                GameMap::generate_on(MapSpec { seed, theatre, players: 2 }, 1)
            };
            let going: Vec<_> = (seed..seed + 6).map(|n| s.spawn(move || of(n))).collect();
            going.into_iter().map(|g| g.join().expect("a world")).collect()
        });
        for map in maps.into_iter().map(Arc::new) {
            for slot in 0..map.seats().len().min(2) {
                looked += 1;
                let ground = Ground { keep: map.seats()[slot].keep, map: map.clone(), slot };
                if ground.suits() && ground.closes() {
                    found.push(ground);
                    break;
                }
            }
        }
        if found.len() >= many || looked > 1200 {
            break;
        }
    }
    println!("{} grounds out of {looked} seats", found.len());
    found.truncate(many);
    found
}

/// A place a man can stand, as near as may be.
fn open(map: &GameMap, at: Tile) -> V2 {
    map.nearest_open(Domain::Land, at.centre(), 8).unwrap_or(at.centre())
}

/// Goods by what they are worth beside each other, as the battle example counts them.
fn value(p: &Goods) -> i32 {
    let of = |g| p.get(g);
    of(Good::Food) + of(Good::Wood) + of(Good::Stone) + of(Good::Gold) * 3 / 2 + 4 * (of(Good::Arms) + of(Good::Iron)) + 5 * of(Good::Pitch)
}

fn t(x: i32, y: i32) -> Tile {
    Tile::new(x, y)
}

fn piece(app: &mut App, kind: BuildingKind, at: Tile, facing: u8, level: u8) {
    let b = Building { kind, at, facing, level, state: BuildState::Standing };
    let map = app.world().resource::<Map>().clone();
    if b.tiles().all(|p| map.buildable(p) && app.world().resource::<Works>().cell(p).is_none()) {
        raise_piece(app.world_mut(), 1, kind, at, facing, level);
    }
}

/// A square of wall `half` tiles from the Keep, with a gate in its south or north
/// side and a stair inside each side.
fn ring(app: &mut App, keep: Tile, half: i32, thick: i32, level: u8, south: bool) {
    let side = if south { 1 } else { -1 };
    piece(app, BuildingKind::Gatehouse, t(keep.tx, keep.ty + side * half), 0, 1);
    for depth in 0..thick {
        let h = half - depth;
        for n in -h..=h {
            for (x, y) in [(n, h), (n, -h), (h, n), (-h, n)] {
                let gateway = (0..2).contains(&x) && y == side * h && depth > 0;
                if !gateway {
                    piece(app, BuildingKind::Wall, t(keep.tx + x, keep.ty + y), 0, level);
                }
            }
        }
    }
    let inner = half - thick;
    for (x, y, facing) in [(4, inner, 2), (-4, -inner, 0), (inner, -3, 3), (-inner, 3, 1)] {
        piece(app, BuildingKind::Stair, t(keep.tx + x, keep.ty + y), facing, 1);
    }
}

fn build(app: &mut App, keep: Tile, castle: Castle) {
    let corners = |app: &mut App, h: i32| {
        for (x, y) in [(-h, -h), (h - 1, -h), (-h, h - 1), (h - 1, h - 1)] {
            piece(app, BuildingKind::Tower, t(keep.tx + x, keep.ty + y), 0, 1);
        }
    };
    let ditch = |app: &mut App, h: i32| {
        for n in -h..=h {
            for (x, y) in [(n, h), (n, -h), (h, n), (-h, n)] {
                // The road to the gate stays dry.
                if !(-1..3).contains(&x) {
                    piece(app, BuildingKind::Ditch, t(keep.tx + x, keep.ty + y), 0, 1);
                }
            }
        }
    };
    match castle {
        Castle::Bare => ring(app, keep, 8, 1, 1, true),
        Castle::Thick => ring(app, keep, 9, 3, 2, true),
        Castle::Gatehouse => {
            piece(app, BuildingKind::Tower, t(keep.tx - 2, keep.ty + 8), 0, 1);
            piece(app, BuildingKind::Tower, t(keep.tx + 2, keep.ty + 8), 0, 1);
            ring(app, keep, 8, 1, 2, true);
            ditch(app, 11);
            // Pitch right under the gate, where a ram has to stand.
            for y in 9..11 {
                for x in 0..2 {
                    piece(app, BuildingKind::PitchTrench, t(keep.tx + x, keep.ty + y), 0, 1);
                }
            }
        }
        Castle::Concentric => {
            corners(app, 7);
            ring(app, keep, 7, 1, 2, false);
            ring(app, keep, 12, 1, 1, true);
            ditch(app, 14);
        }
    }
}

impl Siegeworks {
    fn begin(ground: &Ground, castle: Castle, approach: Approach, seed: u64) -> Siegeworks {
        let Ground { map, slot, keep } = ground.clone();
        let seat = |player, faction| SeatSetup {
            player,
            name: format!("Salama {player}"),
            faction,
            team: player as u8 - 1,
            control: Control::Human,
        };
        let mut seats = vec![seat(1, Faction::Crusader), seat(2, Faction::Ayyubid)];
        seats.rotate_left(slot);
        let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
        let mut app = App::new();
        app.add_plugins(SimPlugin);
        app.insert_resource(Map(map.clone()));
        app.world_mut().resource_mut::<CommandQueue>().0.push((0, C::Begin(setup)));
        step(app.world_mut());
        let start: Vec<u64> = app
            .world_mut()
            .query_filtered::<&GameId, With<Company>>()
            .iter(app.world())
            .map(|i| i.0)
            .collect();
        for id in start {
            for (man, _) in commands::men_of(app.world(), id) {
                despawn(app.world_mut(), man);
            }
            despawn(app.world_mut(), id);
        }
        build(&mut app, keep, castle);
        piece(&mut app, BuildingKind::Store, keep.step(-4, -2), 0, 1);
        for n in 0..8 {
            setup::spawn_settler(app.world_mut(), 1, open(&map, keep.step(n % 4 - 1, 3)));
        }
        get_mut::<Treasury>(app.world_mut(), 1).expect("a realm").0 =
            Goods::of(&[(Good::Wood, 200), (Good::Stone, 200), (Good::Food, 400), (Good::Gold, 100)]);
        get_mut::<Treasury>(app.world_mut(), 2).expect("a realm").0 = Goods::of(&[(Good::Food, LARDER)]);
        if std::env::args().any(|a| a == "camp") {
            let at = Tile::under(open(&map, keep.step(0, 40)));
            raise_piece(app.world_mut(), 2, BuildingKind::Camp, at, 0, 1);
        }

        let mut raise =
            |player: u64, kind: CompanyKind, n: i32, at: Tile, gap: i32, facing: u8| -> Vec<u64> {
                (0..n)
                    .map(|i| {
                        let stray = hash2_u32(i, at.ty, seed as u32 ^ player as u32) % 5;
                        let at = at.step((2 * i - n + 1) * gap / 2 + stray as i32 - 2, 0);
                        raise_company(
                            app.world_mut(),
                            player,
                            kind,
                            usize::from(company_def(kind).men),
                            open(&map, at),
                            facing,
                        )
                    })
                    .collect()
            };
        let mut guard = raise(1, CompanyKind::Crossbows, 2, keep.step(0, 4), 6, 4);
        guard.extend(raise(1, CompanyKind::Sergeants, 2, keep.step(0, 2), 9, 4));
        use Approach as A;
        use CompanyKind as K;
        // Nine companies against four, whatever they are.
        let tool = match approach {
            A::Ram => Some(K::Ram),
            A::Bombard => Some(K::Mangonel),
            A::Fire => Some(K::Naffatun),
            A::Sap | A::Escalade | A::Starve | A::Combined => None,
        };
        let mut tools = tool.map_or(Vec::new(), |k| raise(2, k, 2, keep.step(0, 34), 5, 12));
        if approach == A::Combined {
            tools.extend(raise(2, K::Mangonel, 2, keep.step(-4, 34), 5, 12));
            tools.extend(raise(2, K::Ram, 1, keep.step(2, 34), 5, 12));
        }
        let foot = raise(2, K::SpearGuard, 7 - tools.len() as i32, keep.step(0, 36), 7, 12);
        let bows = raise(2, K::Archers, 2, keep.step(0, 32), 9, 12);
        let mut walls: Vec<u64> = app
            .world_mut()
            .query::<(&GameId, &Building)>()
            .iter(app.world())
            .filter(|(_, b)| b.kind == BuildingKind::Wall)
            .map(|(id, _)| id.0)
            .collect();
        walls.sort_unstable();
        let mut worth = [0; 2];
        for (o, c) in app.world_mut().query::<(&Owner, &Company)>().iter(app.world()) {
            worth[o.0 as usize - 1] += value(&company_def(c.kind).price) + 12 * i32::from(company_def(c.kind).men);
        }
        for b in app.world_mut().query::<&Building>().iter(app.world()) {
            if structures::structure_def(b.kind).pen != structures::Pen::Line && !matches!(b.kind, BuildingKind::Tower | BuildingKind::Gatehouse | BuildingKind::Stair | BuildingKind::Camp) {
                continue;
            }
            worth[usize::from(b.kind == BuildingKind::Camp)] += value(&structures::price_at(b.kind, b.level));
        }
        let gates: Vec<u64> =
            app.world_mut().query::<(&GameId, &Gate)>().iter(app.world()).map(|(id, _)| id.0).collect();
        for building in gates {
            let shut = C::SetGate { building, stance: GateStance::Shut };
            app.world_mut().resource_mut::<CommandQueue>().0.push((1, shut));
        }
        for _ in 0..8 {
            step(app.world_mut());
        }
        Siegeworks {
            app,
            castle,
            approach,
            seed,
            tools,
            foot,
            bows,
            guard,
            walls,
            keep,
            worth,
            looks: [0; 2],
            astar: AStar::new(),
            target: 0,
            breached: None,
            storming: false,
            rushing: false,
        }
    }

    fn give(&mut self, player: u64, companies: &[u64], task: Task, subject: u64, at: V2) {
        let w = self.app.world_mut();
        for &id in companies {
            let Some(now) = get::<Orders>(w, id).map(|o| o.now) else { continue };
            let same = now.task == task && now.subject == subject && (subject != 0 || dist2(now.at, at) < 9);
            if same || get::<Nerve>(w, id).is_some_and(|n| n.broken) {
                continue;
            }
            let facing = if player == 2 { Some(12) } else { None };
            let intent = Intent { subject, facing, ..Intent::to(task, at) };
            w.resource_mut::<CommandQueue>()
                .0
                .push((player, C::Order { companies: vec![id], intent, queued: false }));
        }
    }

    fn building(&self, id: u64) -> Option<Building> {
        get::<Building>(self.app.world(), id).copied().filter(|b| b.standing())
    }

    fn spot(&self, company: u64) -> Option<V2> {
        get::<Route>(self.app.world(), company).map(|r| r.anchor)
    }

    fn steady(&self, ids: &[u64]) -> Vec<u64> {
        let w = self.app.world();
        ids.iter().copied().filter(|&id| get::<Nerve>(w, id).is_some_and(|n| !n.broken)).collect()
    }

    /// Whether the besieger's foot can walk from their lines to the Keep.
    fn way_in(&mut self) -> bool {
        let (from, yard) = (Spot::ground(self.keep.step(0, 30).centre()), Spot::ground(self.keep.step(3, 0).centre()));
        let kind = CompanyKind::SpearGuard;
        !systems::path_between(self.app.world(), &mut self.astar, 1, kind, from, yard).is_empty()
    }

    /// The piece this approach goes for: the outermost still in the way.
    fn pick(&mut self) -> u64 {
        let outer = {
            let w = self.app.world_mut();
            let mut q = w.query::<&Building>();
            q.iter(w).any(|b| b.kind == BuildingKind::Gatehouse && b.standing() && b.at.ty > self.keep.ty)
        };
        let gates = matches!(self.approach, Approach::Ram | Approach::Fire) || self.approach == Approach::Combined && outer;
        // With the outer gate down there is no need to take the outer wall as well.
        let inner = self.approach == Approach::Combined && self.heap().is_some();
        let w = self.app.world_mut();
        let mut q = w.query::<(&GameId, &Owner, &Building)>();
        // Which stretch differs from siege to siege.
        let x = self.keep.tx - 5 + (self.seed as i32 * 3) % 11;
        q.iter(w)
            .filter(|(_, o, b)| o.0 == 1 && b.standing())
            .filter(
                |(_, _, b)| {
                    if gates { b.kind == BuildingKind::Gatehouse } else { b.kind == BuildingKind::Wall }
                },
            )
            .filter(|(_, _, b)| b.centre().y > Fx::from_num(self.keep.ty + 5) || gates)
            .filter(|(_, _, b)| !inner || b.at.ty < self.keep.ty + 10)
            // One stretch, all the way through, before the next.
            .min_by_key(|(id, _, b)| (if gates { 0 } else { (b.at.tx - x).abs() }, -b.at.ty, id.0))
            .map_or(0, |(id, ..)| id.0)
    }

    fn besiege(&mut self, tick: u64) {
        if self.approach == Approach::Starve {
            let ring: Vec<u64> = self.foot.iter().chain(&self.bows).copied().collect();
            let posts =
                [(-20, 0), (-15, 15), (0, 20), (15, 15), (20, 0), (15, -15), (0, -20), (-15, -15), (12, 18)];
            for (id, (x, y)) in ring.into_iter().zip(posts) {
                // Near enough to shut the place up, far enough from the bows.
                let far = if self.castle == Castle::Concentric { 26 } else { 21 };
                // Those bound for the far side go round it out of bowshot.
                let round = y < 0 && tick < 30 * TICKS_PER_SECOND;
                let post =
                    if round { (if x < 0 { -32 } else { 32 }, -15) } else { (x * far / 20, y * far / 20) };
                self.give(2, &[id], Task::March, 0, self.keep.step(post.0, post.1).centre());
            }
            return;
        }
        if self.building(self.target).is_none() {
            self.target = self.pick();
        }
        let (tools, foot, bows) = (self.tools.clone(), self.steady(&self.foot), self.bows.clone());
        // One hole is not enough for a captain who has the ram at work on another.
        let gate = self.building(self.target).is_some_and(|b| b.kind == BuildingKind::Gatehouse);
        let open = self.way_in() && !(self.approach == Approach::Combined && gate);
        if open && self.breached.is_none() {
            self.breached = Some(tick);
        }
        let aim = self.building(self.target).map_or(self.keep.step(0, 9).centre(), |b| b.centre());
        let up: Vec<u64> = foot.iter().copied().filter(|&id| self.aloft(id) >= 5).collect();
        let line = |n: usize, gap: i32, back: Fx| aim.add(V2::new(Fx::from_num(n as i32 * gap - gap), back));
        if !self.storming {
            // Everybody forms up out of bowshot, so the wall has many marks at once.
            let all: Vec<u64> = foot.iter().chain(&tools).chain(&bows).copied().collect();
            let ready = all.iter().filter_map(|&id| self.spot(id)).all(|p| p.y < aim.y + fx!("21"));
            self.storming = ready || tick > 40 * TICKS_PER_SECOND;
            for (n, id) in foot.iter().enumerate() {
                self.give(2, &[*id], Task::March, 0, line(n, 6, fx!("16")));
            }
            for (n, id) in tools.iter().chain(&bows).enumerate() {
                self.give(2, &[*id], Task::March, 0, line(n, 6, fx!("18")));
            }
            return;
        }
        let into = if open { &foot } else { &up };
        // Through a breach they go together or they are cut up one by one.
        let massed = into.iter().filter_map(|&id| self.spot(id)).filter(|p| dist2(*p, aim) < 100).count();
        let late = self.breached.is_some_and(|b| tick > b + 30 * TICKS_PER_SECOND);
        self.rushing |= massed * 4 >= into.len() * 3 || late;
        if open && !self.rushing {
            for (n, id) in into.iter().enumerate() {
                self.give(2, &[*id], Task::March, 0, line(n % 4, 4, Fx::from_num(4 + n as i32 / 4 * 3)));
            }
        } else {
            self.give(2, into, Task::Advance, 0, self.keep.step(2, 3).centre());
        }
        if open {
            self.give(2, &tools, Task::Hold, 0, aim.add(V2::new(Fx::ZERO, fx!("9"))));
        } else {
            let target = self.target;
            let waiting: Vec<u64> = foot.iter().copied().filter(|id| !up.contains(id)).collect();
            match self.approach {
                Approach::Combined => self.combine(&waiting, aim),
                Approach::Escalade => {
                    // Ladders on several stretches at once: the bows cannot be at all of them.
                    for (n, id) in waiting.into_iter().enumerate() {
                        let x = Tile::under(aim).tx + [0, 6, -6, 3, -3, 9][n % 6];
                        let wall = self.outermost(x).unwrap_or(target);
                        self.give(2, &[id], Task::Occupy, wall, aim);
                    }
                }
                Approach::Sap => {
                    // Two companies dig in turns, the rest wait for the wall to go.
                    for (n, id) in waiting.into_iter().enumerate() {
                        match n {
                            0 | 1 => self.give(2, &[id], Task::Attack, target, aim),
                            _ => self.give(2, &[id], Task::March, 0, line(n, 6, fx!("16"))),
                        }
                    }
                }
                _ => {
                    let alight = get::<Burning>(self.app.world(), target).is_some();
                    if self.approach == Approach::Fire && alight {
                        // The pitch is doing its work: out of bowshot until it dies down.
                        self.give(2, &tools, Task::March, 0, line(1, 6, fx!("16")));
                    } else {
                        self.give(2, &tools, Task::Attack, target, aim);
                    }
                    // A ram does not cross a heap of stones, so somebody clears the last gate away.
                    let heap = self.heap();
                    for (n, id) in waiting.into_iter().enumerate() {
                        match self.approach {
                            Approach::Ram if n == 2 && heap.is_some() => {
                                self.give(2, &[id], Task::Fill, 0, heap.expect("tested above"));
                            }
                            Approach::Fire if n < 1 && !alight => {
                                self.give(2, &[id], Task::March, 0, line(1, 6, fx!("3")))
                            }
                            Approach::Ram if n < 2 => {
                                self.give(2, &[id], Task::March, 0, line(n, 6, fx!("2.5")))
                            }
                            _ => self.give(2, &[id], Task::March, 0, line(n, 6, fx!("16"))),
                        }
                    }
                }
            }
        }
        for (n, id) in bows.into_iter().enumerate() {
            // Close enough to keep heads down, unless the engines need no help.
            let idle = matches!(self.approach, Approach::Bombard | Approach::Combined) && !self.near_gate() || get::<Burning>(self.app.world(), self.target).is_some();
            let towers = self.approach == Approach::Combined && idle;
            let back = if towers { fx!("16") } else if idle { fx!("11") } else { fx!("4.5") };
            // Told to march they would go after the first head on the wall.
            let task = if idle { Task::Hold } else { Task::March };
            self.give(2, &[id], task, 0, line(n, 7, back));
        }
    }

    /// Everything at once: stones for the towers by the gate, somebody to draw the
    /// fire out of the pitch, the ram behind him, and ladders on either side once the
    /// garrison has the gate to think of.
    fn combine(&mut self, waiting: &[u64], gate: V2) {
        let w = self.app.world_mut();
        let mut q = w.query::<(&GameId, &Building, Option<&Burning>)>();
        let mut towers: Vec<(Fx, u64, V2)> = Vec::new();
        let (mut pitch, mut fire) = (false, false);
        for (id, b, burning) in q.iter(w) {
            let near = dist2(b.centre(), gate);
            match b.kind {
                BuildingKind::Tower if b.standing() && near < 25 => towers.push((near, id.0, b.centre())),
                BuildingKind::PitchTrench if near < 16 => {
                    fire |= burning.is_some();
                    pitch |= b.standing() && burning.is_none();
                }
                _ => {}
            }
        }
        towers.sort_unstable_by_key(|p| (p.0, p.1));
        let (engines, ram) = ([self.tools[0], self.tools[1]], self.tools[2]);
        let mark = towers.first().map_or((self.target, gate), |p| (p.1, p.2));
        self.give(2, &engines, Task::Attack, mark.0, mark.1);
        let back = |by: Fx| gate.add(V2::new(Fx::ZERO, by));
        let heap = self.heap();
        if let (Some(heap), Some(&first)) = (heap, waiting.last()) {
            self.give(2, &[first], Task::Fill, 0, heap);
        }
        let gate_stands = self.building(self.target).is_some_and(|b| b.kind == BuildingKind::Gatehouse);
        let ready = towers.is_empty() && !pitch && !fire && gate_stands;
        if ready {
            self.give(2, &[ram], Task::Attack, self.target, gate);
        } else {
            self.give(2, &[ram], Task::March, 0, back(fx!("14")));
        }
        // Ladders go up when the gate is about to go, so nobody waits long below.
        let half = get::<Health>(self.app.world(), self.target).is_some_and(|h| h.hp * 2 < h.max);
        // With the ram lost it is axes for the gate and ladders beside it.
        let lost = self.steady(&[ram]).is_empty();
        let busy = half && (lost || self.spot(ram).is_some_and(|p| dist2(p, gate) < 16));
        for (n, &id) in waiting.iter().enumerate() {
            match n {
                0 if pitch && towers.is_empty() && !fire => self.give(2, &[id], Task::March, 0, back(fx!("3"))),
                0 if ready && lost => self.give(2, &[id], Task::Attack, self.target, gate),
                0 if ready && busy => self.give(2, &[id], Task::March, 0, back(fx!("4"))),
                1 | 2 if busy || !gate_stands => {
                    let x = Tile::under(gate).tx + if n == 1 { -5 } else { 6 };
                    if let Some(wall) = self.outermost(x) {
                        self.give(2, &[id], Task::Occupy, wall, gate);
                    }
                }
                _ if heap.is_some() && Some(&id) == waiting.last() => {}
                _ => self.give(2, &[id], Task::March, 0, back(fx!("15")).add(V2::new(Fx::from_num(n as i32 * 6 - 9), Fx::ZERO))),
            }
        }
    }

    /// Whether an engine is at the wall and wants covering.
    fn near_gate(&self) -> bool {
        let Some(at) = self.building(self.target).map(|b| b.centre()) else { return false };
        self.tools.iter().chain(&self.foot).filter_map(|&id| self.spot(id)).any(|p| dist2(p, at) < 25)
    }

    /// Where a gatehouse came down.
    fn heap(&mut self) -> Option<V2> {
        let w = self.app.world_mut();
        let mut q = w.query::<&Building>();
        q.iter(w)
            .find(|b| b.kind == BuildingKind::Gatehouse && b.state == BuildState::Rubble)
            .map(|b| b.centre())
    }

    /// The outermost standing wall on a line running north from the camp.
    fn outermost(&mut self, x: i32) -> Option<u64> {
        let past = if self.approach == Approach::Combined && self.heap().is_some() { 5 } else { 0 };
        let works = self.app.world().resource::<Works>();
        (past..14)
            .filter_map(|d| works.cell(t(x, self.keep.ty + 14 - d)))
            .find(|c| c.kind == BuildingKind::Wall && c.state == BuildState::Standing)
            .map(|c| c.id)
    }

    fn aloft(&self, id: u64) -> usize {
        let w = self.app.world();
        commands::men_of(w, id)
            .iter()
            .filter(|m| w.get::<Body>(m.1).is_some_and(|b| b.layer == Layer::Walkway))
            .count()
    }

    fn defend(&mut self, tick: u64) {
        // Where the nearest besieger that matters stands.
        let danger: Vec<V2> = self.tools.iter().chain(&self.foot).filter_map(|&id| self.spot(id)).collect();
        let Some(danger) = danger.into_iter().min_by_key(|p| dist2(*p, self.keep.centre())) else { return };
        let mut stretch: Vec<(Fx, u64, V2)> = self
            .walls
            .iter()
            .filter_map(|&id| Some((id, self.building(id)?.centre())))
            .map(|(id, at)| (dist2(at, danger), id, at))
            .collect();
        stretch.sort_unstable_by_key(|s| (s.0, s.1));
        let guard = self.guard.clone();
        // A tower near enough sweeps the foot of the wall; else the wall itself.
        let mut posts: Vec<(Fx, u64, V2)> = {
            let mut q = self.app.world_mut().query::<(&GameId, &Building)>();
            q.iter(self.app.world())
                .filter(|(_, b)| b.kind == BuildingKind::Tower && b.standing())
                .map(|(id, b)| (dist2(b.centre(), danger), id.0, b.centre()))
                .filter(|p| p.0 < 196)
                .collect()
        };
        posts.sort_unstable_by_key(|p| (p.0, p.1));
        posts.truncate(2);
        for s in &stretch {
            if posts.len() < 2 && posts.iter().all(|p| dist2(p.2, s.2) > 16) {
                posts.push(*s);
            }
        }
        for (&id, &(_, post, at)) in guard[..2].iter().zip(&posts) {
            // Moving along the wall costs shots, so only for a real change.
            let now = get::<Orders>(self.app.world(), id).map_or(0, |o| o.now.subject);
            if self.building(now).is_none_or(|b| dist2(b.centre(), at) > 36) {
                self.give(1, &[id], Task::Occupy, post, at);
            }
        }
        if self.approach == Approach::Starve {
            self.sally(tick);
            return;
        }
        // An awake garrison runs to where the ladders go up.
        let mut ladders: Vec<(u64, V2)> = {
            let mut q = self.app.world_mut().query::<(&GameId, &Ladder, &Building)>();
            q.iter(self.app.world()).map(|(id, _, b)| (id.0, b.centre())).collect()
        };
        ladders.sort_unstable_by_key(|l| l.0);
        if self.breached.is_none() && !ladders.is_empty() {
            for &id in &guard[2..] {
                let Some(at) = self.spot(id) else { continue };
                let Some(n) = (0..ladders.len()).min_by_key(|&n| (dist2(ladders[n].1, at), n)) else { break };
                let (wall, top) = ladders[n];
                self.give(1, &[id], Task::Occupy, wall, top);
                ladders.retain(|l| dist2(l.1, top) > 25);
            }
            return;
        }
        let way = danger.sub(self.keep.centre());
        let inward = way.scale(fx!("5") / way.len().max(Fx::ONE));
        self.give(1, &guard[2..3], Task::March, 0, self.keep.centre().add(inward));
        // Every other castellan sends his reserve out against engines and diggers.
        let bold = self.seed % 2 == 1 && tick > 60 * TICKS_PER_SECOND && self.breached.is_none();
        let prey = self
            .tools
            .iter()
            .chain(self.foot.first())
            .filter_map(|&id| self.spot(id))
            .min_by_key(|p| dist2(*p, self.keep.centre()));
        match prey.filter(|p| {
            bold && matches!(self.approach, Approach::Bombard | Approach::Sap | Approach::Combined)
                && dist2(*p, self.keep.centre()) < 900
        }) {
            Some(p) => self.give(1, &guard[3..], Task::March, 0, p),
            None => self.give(1, &guard[3..], Task::March, 0, self.keep.centre().add(inward.scale(fx!("0.8")))),
        }
        let near = |a: V2, b: V2, r: i64| dist2(a, b) < r * r;
        let trench = {
            let w = self.app.world_mut();
            let mut q = w.query::<(&GameId, &Building)>();
            q.iter(w)
                .filter(|(_, b)| b.kind == BuildingKind::PitchTrench && b.standing())
                .map(|(id, b)| (id.0, b.centre()))
                .min_by_key(|p| p.0)
        };
        if let Some((id, at)) = trench
            && self.tools.iter().chain(&self.foot).filter_map(|&c| self.spot(c)).any(|p| near(p, at, 3))
        {
            self.app.world_mut().resource_mut::<CommandQueue>().0.push((1, C::Ignite { building: id }));
        }
    }

    /// Every other castellan does not wait for hunger: he goes out at one camp with
    /// all his foot, and comes home when it is broken.
    fn sally(&mut self, tick: u64) {
        let guard = self.guard.clone();
        let foot = self.steady(&guard[2..]);
        let camps = self.steady(&[self.foot.clone(), self.bows.clone()].concat());
        let nearest =
            camps.iter().filter_map(|&id| self.spot(id)).min_by_key(|p| dist2(*p, self.keep.step(0, 12).centre()));
        let out = self.seed % 2 == 1 && tick > 90 * TICKS_PER_SECOND && self.men(&foot) >= 14;
        let gates: Vec<u64> = {
            let mut q = self.app.world_mut().query::<(&GameId, &Gate)>();
            q.iter(self.app.world()).map(|(id, _)| id.0).collect()
        };
        for building in gates {
            let stance = if out { GateStance::Open } else { GateStance::Auto };
            if get::<Gate>(self.app.world(), building).is_some_and(|g| g.stance != stance) {
                self.app
                    .world_mut()
                    .resource_mut::<CommandQueue>()
                    .0
                    .push((1, C::SetGate { building, stance }));
            }
        }
        match nearest.filter(|_| out) {
            Some(p) => self.give(1, &foot, Task::March, 0, p),
            None => self.give(1, &foot, Task::March, 0, self.keep.step(0, 4).centre()),
        }
    }

    fn terms(&mut self, tick: u64) {
        let w = self.app.world_mut();
        let mut q = w.query::<(&GameId, &Siege, &Building)>();
        let Some((keep, siege)) =
            q.iter(w).filter(|(.., b)| b.kind == BuildingKind::Keep).map(|(id, s, _)| (id.0, *s)).next()
        else {
            return;
        };
        if self.breached.is_none() && tick >= siege.since + 60 * TICKS_PER_SECOND {
            self.breached = Some(tick);
        }
        let mut say = |p, c| w.resource_mut::<CommandQueue>().0.push((p, c));
        match siege.terms {
            Terms::Offered { .. } => {
                say(1, C::AnswerTerms { place: keep, accept: tick >= siege.since + HUNGER })
            }
            Terms::None | Terms::Refused { .. } => say(2, C::OfferTerms { place: keep }),
            Terms::Accepted => {}
        }
    }

    fn play(mut self, tell: bool) -> Outcome {
        for n in 0..LIMIT {
            if n % 40 == 0 {
                self.besiege(n);
                let w = self.app.world();
                let want = |s: &Supply| s.fed < supply::HUNGRY || water::parched(s.thirst);
                let some = self.foot.iter().chain(&self.bows).any(|&id| get::<Supply>(w, id).is_some_and(want));
                self.looks = [self.looks[0] + 1, self.looks[1] + u32::from(some)];
                self.defend(n);
                if self.approach == Approach::Starve {
                    self.terms(n);
                }
            }
            step(self.app.world_mut());
            if tell && n % (20 * TICKS_PER_SECOND) == 0 {
                self.tell(n);
            }
            if n % 20 == 0
                && let Some(won) = self.decided()
            {
                return self.end(won, n);
            }
        }
        self.end(false, LIMIT)
    }

    fn men(&self, ids: &[u64]) -> usize {
        self.steady(ids).iter().map(|&id| commands::men_of(self.app.world(), id).len()).sum()
    }

    fn decided(&mut self) -> Option<bool> {
        let w = self.app.world_mut();
        let mut q = w.query::<(&Owner, &Building)>();
        if !q.iter(w).any(|(o, b)| o.0 == 1 && b.kind == BuildingKind::Keep) {
            return Some(true);
        }
        let lit = get::<Burning>(self.app.world(), self.target).is_some();
        let spent =
            !self.tools.is_empty() && !lit && self.breached.is_none() && self.steady(&self.tools).is_empty();
        if self.men(&self.foot) < 25 || spent {
            return Some(false);
        }
        let inside = self
            .steady(&self.foot)
            .iter()
            .flat_map(|&id| commands::men_of(self.app.world(), id))
            .filter(|m| {
                self.app
                    .world()
                    .get::<Body>(m.1)
                    .is_some_and(|b| b.layer == Layer::Ground && dist2(b.pos, self.keep.centre()) < 49)
            })
            .count();
        // The yard is theirs once nobody is left to dispute it on foot.
        (inside >= 10 && self.men(&self.guard[2..]) <= 4).then_some(true)
    }

    fn end(&mut self, won: bool, ended: u64) -> Outcome {
        let lost = [1, 2].map(|p| get::<Tally>(self.app.world(), p).map_or(0, |t| t.lost));
        let left = get::<Treasury>(self.app.world(), 2).map_or(0, |t| t.0.get(Good::Food));
        let short = self.looks[1] * 100 / self.looks[0].max(1);
        Outcome { won, breached: self.breached, ended, lost, worth: self.worth, eaten: LARDER - left, short }
    }

    fn tell(&self, tick: u64) {
        let w = self.app.world();
        let hp = get::<Health>(w, self.target).map_or(0, |h| h.hp);
        let mine = get::<Mine>(w, self.target).map_or(Fx::ZERO, |m| m.done);
        let ladder = get::<Ladder>(w, self.target).map(|l| (l.done.to_num::<i32>(), l.up));
        println!(
            "  {:>3} s  besiegers {:>3} steady, {} engines  garrison {:>2} steady  target {:?} hp {hp} dug {:.0} ladder {ladder:?}  aloft {}  way in {}",
            tick / 20,
            self.men(&self.foot) + self.men(&self.bows),
            self.steady(&self.tools).len(),
            self.men(&self.guard),
            self.building(self.target).map(|b| (b.kind, b.at.tx, b.at.ty)),
            mine.to_num::<f64>(),
            self.foot.iter().map(|&id| self.aloft(id)).sum::<usize>(),
            self.breached.is_some(),
        );
        for &id in self.guard.iter().chain(&self.tools).chain(&self.foot).chain(&self.bows) {
            let Some(c) = get::<Company>(w, id) else { continue };
            let (o, r) = (get::<Orders>(w, id).expect("a company"), get::<Route>(w, id).expect("a company"));
            let (n, k) = (get::<Nerve>(w, id).expect("a company"), get::<Contact>(w, id).expect("a company"));
            println!(
                "      {:<12} {:>2} men  {:>2} up  at {:>3},{:>3} {:?}{}{}  {:?} {:?} {}  nerve {:.0}{}  foe {}  kills {}",
                format!("{:?}", c.kind),
                commands::men_of(w, id).len(),
                self.aloft(id),
                r.anchor.x.to_num::<i32>(),
                r.anchor.y.to_num::<i32>(),
                r.layer,
                if r.arrived { " there" } else { "" },
                if r.short { " short" } else { "" },
                o.now.task,
                Tile::under(o.now.at),
                o.now.subject,
                n.now.to_num::<f64>(),
                if n.broken { " BROKEN" } else { "" },
                k.foe,
                c.kills,
            );
            if std::env::var("MEN").is_ok() {
                for (m, e) in commands::men_of(w, id) {
                    let (b, s) = (w.get::<Body>(e).expect("a man"), w.get::<Soldier>(e).expect("a man"));
                    println!("          {m} {:.1},{:.1} {:?} slot {} target {}", b.pos.x, b.pos.y, b.layer, s.slot, s.target);
                }
            }
        }
    }
}

fn median(mut v: Vec<u64>) -> Option<u64> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

/// Wall-clock spent between marks, by tick.
#[derive(Resource)]
struct Clock {
    at: std::time::Instant,
    know: Vec<u128>,
    works: Vec<u128>,
}

fn start(mut c: ResMut<Clock>) {
    c.at = std::time::Instant::now();
}

fn know_done(mut c: ResMut<Clock>) {
    let spent = c.at.elapsed().as_nanos();
    c.know.push(spent);
}

fn works_done(mut c: ResMut<Clock>) {
    let spent = c.at.elapsed().as_nanos();
    c.works.push(spent);
}

fn cost() {
    let side = 192;
    let mut rows = vec![vec!['.'; side]; side];
    let seats: Vec<Tile> = (0..8).map(|n| t(30 + n % 4 * 44, 60 + n / 4 * 70)).collect();
    for (n, s) in seats.iter().enumerate() {
        rows[s.ty as usize][s.tx as usize] = char::from(b'1' + n as u8);
    }
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let map = GameMap::from_ascii(&art.join("\n"));
    let seat = |player: u64| SeatSetup {
        player,
        name: format!("Salama {player}"),
        faction: if player % 2 == 1 { Faction::Crusader } else { Faction::Ayyubid },
        team: (player as u8 - 1) % 4,
        control: Control::Human,
    };
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: (1..=8).map(seat).collect() };
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    let clock = Clock { at: std::time::Instant::now(), know: Vec::new(), works: Vec::new() };
    app.insert_resource(clock).insert_resource(Map(Arc::new(map))).add_systems(
        SimSchedule,
        (
            start.after(SimSet::Command).before(SimSet::Know),
            know_done.after(SimSet::Know).before(SimSet::Think),
            start.after(SimSet::March).before(systems::CastleWork).ambiguous_with_all(),
            works_done.in_set(SimSet::Fight).before(systems::Blows::Men),
        ),
    );
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, C::Begin(setup)));
    step(app.world_mut());
    let mut pieces = 0;
    for (n, s) in seats.iter().enumerate() {
        let player = n as u64 + 1;
        let mut walls = Vec::new();
        for h in [7, 8, 12] {
            for i in -h..=h {
                for (x, y) in [(i, h), (i, -h), (h, i), (-h, i)] {
                    let at = s.step(x, y);
                    if app.world().resource::<Works>().cell(at).is_none() {
                        walls.push(raise_piece(app.world_mut(), player, BuildingKind::Wall, at, 0, 1));
                    }
                }
            }
        }
        pieces += walls.len();
    }
    // Everybody besieges his neighbour: diggers, ladders, engines and bows.
    let kinds = [
        CompanyKind::Levy,
        CompanyKind::Levy,
        CompanyKind::Mangonel,
        CompanyKind::Crossbows,
        CompanyKind::Archers,
    ];
    for n in 0..seats.len() {
        let player = n as u64 + 1;
        let mut men = 0;
        let mut i = 0;
        while men < 200 {
            let kind = kinds[i as usize % kinds.len()];
            let foe = seats[(n + 1) % 8];
            let at = foe.step(-14 + i % 5 * 7, 15 + i / 5 * 3);
            let many = usize::from(company_def(kind).men);
            let id = raise_company(app.world_mut(), player, kind, many, at.centre(), 0);
            men += many;
            let wall =
                app.world().resource::<Works>().cell(foe.step(-10 + i % 5 * 5, 12)).map_or(0, |c| c.id);
            let task = if i % 2 == 0 { Task::Attack } else { Task::Occupy };
            let intent = Intent { subject: wall, ..Intent::to(task, foe.step(0, 12).centre()) };
            app.world_mut()
                .resource_mut::<CommandQueue>()
                .0
                .push((player, C::Order { companies: vec![id], intent, queued: false }));
            i += 1;
        }
    }
    for _ in 0..200 {
        step(app.world_mut());
    }
    {
        let mut c = app.world_mut().resource_mut::<Clock>();
        c.know.clear();
        c.works.clear();
    }
    let whole = std::time::Instant::now();
    let ticks = 1200;
    for _ in 0..ticks {
        step(app.world_mut());
    }
    let each = whole.elapsed().as_nanos() / ticks;
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running, "nothing was timed");
    let men = app.world_mut().query::<&Soldier>().iter(app.world()).count();
    let c = app.world().resource::<Clock>();
    let show = |name: &str, v: &[u128], per: u128| {
        let ran: Vec<u128> = v.iter().copied().filter(|&n| n > 2_000).collect();
        let total: u128 = v.iter().sum();
        println!(
            "{name:<22} worst {:>7.3} ms   mean of beats {:>7.3} ms   per tick {:>7.3} ms",
            v.iter().max().copied().unwrap_or(0) as f64 / 1e6,
            total as f64 / ran.len().max(1) as f64 / 1e6,
            total as f64 / per as f64 / 1e6
        );
    };
    println!("8 players, {men} men, {pieces} pieces of wall");
    show("sight", &c.know, ticks);
    show("castle and besieger", &c.works, ticks);
    println!("whole tick {:.3} ms", each as f64 / 1e6);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "cost") {
        return cost();
    }
    let tell = args.iter().any(|a| a == "-v");
    let number: Option<u64> = args.iter().find_map(|a| a.parse().ok());
    // Told in full, the number names the one siege to tell.
    let seeds = if tell { number.unwrap_or(0)..number.unwrap_or(0) + 1 } else { 0..number.unwrap_or(6) };
    let named = |name: String| {
        let words: Vec<&String> = args.iter().filter(|a| a.parse::<u64>().is_err() && *a != "-v" && *a != "camp").collect();
        move |all: &[String]| {
            let any = words.iter().any(|w| all.iter().any(|n| n.eq_ignore_ascii_case(w)));
            !any || words.iter().any(|w| name.eq_ignore_ascii_case(w))
        }
    };
    let castles = CASTLES.map(|c| format!("{c:?}"));
    let approaches = APPROACHES.map(|a| format!("{a:?}"));
    println!(
        "{:<11}{:<10}{:>6}{:>9}{:>10}{:>10}{:>16}{:>16}{:>8}{:>8}",
        "castle", "approach", "won", "sallied", "way in", "decided", "lost def/att", "worth def/att", "eaten", "in want"
    );
    let grounds = grounds(seeds.end as usize);
    for castle in CASTLES {
        for approach in APPROACHES {
            if !named(format!("{castle:?}"))(&castles) || !named(format!("{approach:?}"))(&approaches) {
                continue;
            }
            let runs: Vec<Outcome> = std::thread::scope(|s| {
                let all: Vec<_> = seeds.clone().collect();
                let mut out = Vec::new();
                for some in all.chunks(6) {
                    let going: Vec<_> = some
                        .iter()
                        .map(|&seed| {
                            let ground = &grounds[seed as usize % grounds.len()];
                            s.spawn(move || Siegeworks::begin(ground, castle, approach, seed).play(tell))
                        })
                        .collect();
                    out.extend(going.into_iter().map(|g| g.join().expect("a siege ends")));
                }
                out
            });
            let secs = |v: Option<u64>| v.map_or("never".into(), |t| format!("{} s", t / 20));
            let mean = |i: usize| runs.iter().map(|r| r.lost[i]).sum::<u32>() / runs.len() as u32;
            // Odd sieges are held by a castellan who comes out.
            let bold = |odd: bool| {
                let some: Vec<bool> =
                    seeds.clone().zip(&runs).filter(|(n, _)| (n % 2 == 1) == odd).map(|(_, r)| r.won).collect();
                format!("{}/{}", some.iter().filter(|w| **w).count(), some.len())
            };
            println!(
                "{:<11}{:<10}{:>6}{:>9}{:>10}{:>10}{:>16}{:>16}{:>8}{:>8}",
                format!("{castle:?}"),
                format!("{approach:?}"),
                bold(false),
                bold(true),
                secs(median(runs.iter().filter_map(|r| r.breached).collect())),
                secs(median(runs.iter().map(|r| r.ended).collect())),
                format!("{} / {}", mean(0), mean(1)),
                format!("{} / {}", runs[0].worth[0], runs[0].worth[1]),
                runs.iter().map(|r| r.eaten).sum::<i32>() / runs.len() as i32,
                format!("{}%", runs.iter().map(|r| r.short).sum::<u32>() / runs.len() as u32),
            );
        }
    }
}
