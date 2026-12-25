//! A steward who raises the same town in the same order and differs only in
//! where he puts things. The example measures him and the tests watch him.

use bevy_ecs::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layout {
    /// Everything flung to the edges, each step far from the next.
    Poor,
    /// The first place that fits beside the Keep, as a beginner clicks.
    Plain,
    /// Goes to the good ground, stores at the work, workshops at the stores,
    /// homes among the services and out of the smoke, and paves what is walked.
    Fine,
    /// The same, and orders to match: what lifts the mood comes early, and
    /// spare bread is given out.
    Master,
}

pub const ALL: [Layout; 4] = [Layout::Poor, Layout::Plain, Layout::Fine, Layout::Master];

use BuildingKind::*;
const ORDER: [BuildingKind; 28] = [
    Farm, House, Store, House, Camp, Farm, Well, Barracks, House, Mill, Bakery, House, Farm, Smithy, House, House, Farm, Store,
    Shrine, House, Market, House, Farm, House, House, Farm, House, GreatWork,
];

const MASTERLY: [BuildingKind; 28] = [
    House, Farm, Store, Well, House, Camp, House, Shrine, Farm, House, Mill, Bakery, House, Market, Barracks, House, Farm,
    Store, Smithy, House, House, Farm, House, GreatWork, House, Farm, House, Farm,
];

#[derive(Clone)]
pub struct Steward {
    pub player: u64,
    pub layout: Layout,
    /// Orders placed so far.
    pub done: usize,
    pub refused: usize,
    /// Buildings whose street is laid.
    paved: Vec<u64>,
    /// The heart of the good ground, once chosen.
    heart: Option<V2>,
}


impl Steward {
    pub fn new(player: u64, layout: Layout) -> Steward {
        Steward { player, layout, done: 0, refused: 0, paved: Vec::new(), heart: None }
    }

    /// Looks up once a second and gives at most a few orders.
    pub fn think(&mut self, w: &mut World) {
        if !w.resource::<Tick>().0.is_multiple_of(20) {
            return;
        }
        if self.layout >= Layout::Fine && self.heart.is_none() {
            self.choose_heart(w);
        }
        let me = self.player;
        let mut open = 0;
        let mut mine: Vec<(u64, Building)> = Vec::new();
        for (id, o, b, r) in w.query::<(&GameId, &Owner, &Building, Option<&Raising>)>().iter(w) {
            if o.0 == me {
                open += usize::from(r.is_some() && b.kind != Road);
                mine.push((id.0, *b));
            }
        }
        mine.sort_unstable_by_key(|b| b.0);
        let stock = get::<Treasury>(w, me).unwrap().0;
        let hands_full = 3 + stock.get(Good::Wood).max(0) as usize / 150;
        if open < hands_full
            && let Some(kind) = self.next_up()
        {
            let ready = structure_def(kind).requires.is_none_or(|k| mine.iter().any(|b| b.1.kind == k && b.1.standing()));
            if ready {
                match self.site(w, kind, &mine) {
                    Some(at) => give(w, me, PlayerCommand::Build { kind, at, facing: 0 }),
                    None => self.refused += 1,
                }
                self.done += 1;
            }
        }
        if self.layout >= Layout::Fine {
            self.pave(w, &mine);
        }
        // Stone is what every great plan wants, and merchants bring it for gold.
        let market = mine.iter().any(|b| b.1.kind == Market && b.1.standing());
        if market && stock.get(Good::Gold) > 200 && stock.get(Good::Stone) < 150 {
            give(w, me, PlayerCommand::Trade { sell: Good::Gold, amount: 60, buy: Good::Stone });
        }
        let now = w.resource::<Tick>().0;
        if get::<Feast>(w, me).unwrap().0 <= now && stock.get(Good::Food) > 400 && stock.get(Good::Gold) > 200 {
            give(w, me, PlayerCommand::Feast);
        }
        if self.layout == Layout::Master {
            let ration = match stock.get(Good::Food) {
                350.. => Ration::Double,
                120.. => Ration::Full,
                _ => Ration::Half,
            };
            let policy = *get::<Policy>(w, me).unwrap();
            if policy.ration != ration {
                give(w, me, PlayerCommand::SetPolicy { ration, tax: policy.tax });
            }
        }
        // Whatever stands can be made better once there is stone to spare.
        if open < hands_full && self.done >= 12 {
            let better = |k: BuildingKind| mine.iter().find(|b| {
                b.1.kind == k && b.1.standing() && b.1.level < structure_def(k).levels && get::<Raising>(w, b.0).is_none()
            });
            let next = [GreatWork, Store, House, Smithy, Keep].into_iter().filter_map(better).find(|b| {
                let mut price = labour::work_to_raise(b.1.kind, b.1.level + 1).0;
                price.add(Good::Stone, 40);
                b.1.kind == GreatWork || stock.covers(&price)
            });
            if let Some(b) = next {
                give(w, me, PlayerCommand::Upgrade { building: b.0 });
            }
        }
        let side = get::<Realm>(w, me).unwrap().faction;
        let kind = if side == Faction::Crusader { CompanyKind::Sergeants } else { CompanyKind::SpearGuard };
        if let Some(&(at, _)) = mine.iter().find(|b| b.1.kind == Barracks && get::<Yard>(w, b.0).is_some_and(|y| y.queue.is_empty()))
            && get::<Treasury>(w, me).unwrap().0.covers(&company_def(kind).price)
        {
            give(w, me, PlayerCommand::Raise { at, kind, count: 1 });
        }
    }

    /// The list, and then more of the same for as long as it is played.
    fn next_up(&self) -> Option<BuildingKind> {
        const MORE: [BuildingKind; 14] =
            [Camp, House, Mill, House, Bakery, Farm, House, Store, Smithy, House, Farm, Well, Market, Barracks];
        let order = if self.layout == Layout::Master { &MASTERLY } else { &ORDER };
        order.get(self.done).or(MORE.get((self.done - ORDER.len().min(self.done)) % MORE.len())).copied()
    }

    fn site(&self, w: &mut World, kind: BuildingKind, mine: &[(u64, Building)]) -> Option<Tile> {
        let map = w.resource::<Map>().clone();
        let of = |k: BuildingKind| mine.iter().filter(move |b| b.1.kind == k).map(|b| b.1.centre());
        let home = of(Keep).next()?;
        let near = |to: Option<V2>, p: V2| to.map_or(Fx::ZERO, |t| dist(t, p));
        let nth = of(kind).count() as i32;
        let mut left: Vec<(u64, NodeKind, V2)> = w.query::<(&GameId, &Node)>().iter(w).map(|(id, n)| (id.0, n.kind, n.at)).collect();
        left.sort_unstable_by_key(|n| n.0);
        let served = |p: V2| nth > 0 && of(kind).any(|s| dist2(s, p) < fx!("144"));
        let timber: Vec<V2> =
            left.iter().filter(|n| n.1 == NodeKind::Timber && dist2(n.2, home) < fx!("1600") && !served(n.2)).map(|n| n.2).collect();
        let rock: Vec<V2> = left
            .iter()
            .filter(|n| matches!(n.1, NodeKind::Iron | NodeKind::Stone | NodeKind::Gold) && dist2(n.2, home) < fx!("2000") && !served(n.2))
            .map(|n| n.2)
            .collect();
        // Anybody sees where the nearest rock is once the first is dug out.
        let next_rock = rock.iter().copied().min_by_key(|r| (dist2(*r, home), r.x, r.y)).filter(|_| nth > 0 && kind == Camp);
        let score = |p: V2, t: Tile| -> Fx {
            let from_home = dist(p, home);
            match self.layout {
                Layout::Plain => next_rock.map_or(from_home, |r| dist(r, p)),
                Layout::Poor => {
                    // Away from home, and away from whatever it works with.
                    let mate = match kind {
                        Mill => of(Farm).next(),
                        Bakery => of(Mill).next(),
                        Smithy | Store | Camp => of(Farm).next(),
                        House => of(Bakery).next(),
                        _ => None,
                    };
                    let corner = V2::new(
                        home.x + Fx::from_num(if nth % 2 == 0 { 22 } else { -22 }),
                        home.y + Fx::from_num(if nth % 4 < 2 { 14 } else { -14 }),
                    );
                    let base = (from_home - fx!("24")).abs() + dist(p, corner) / 2;
                    base - near(mate, p)
                }
                Layout::Fine | Layout::Master => {
                    let heart = self.heart.unwrap_or(home);
                    let depot = |p: V2| of(Keep).chain(of(Store)).chain(of(Camp)).map(|s| dist(s, p)).min().unwrap_or(from_home);
                    let smoky = |p: V2| Fx::from_num(20 * i32::from(of(Smithy).any(|s| dist(s, p) <= prospect::FOUL_REACH)));
                    // How far the carriers of a trade would walk to a store here.
                    let walk = |all: &[V2]| {
                        let mut d: Vec<Fx> = all.iter().map(|n| dist(*n, p)).collect();
                        d.sort_unstable();
                        d.truncate(12);
                        let n = d.len().max(1) as i64;
                        d.into_iter().sum::<Fx>() / n
                    };
                    // The square lies between the Keep and the fields.
                    let away = heart.sub(home);
                    let far = away.len().max(Fx::ONE);
                    let square = home.add(away.scale(fx!("5") / far));
                    let ring = |at: V2, r: i64| (dist(at, p) - Fx::from_num(r)).max(Fx::ZERO);
                    match kind {
                        Farm => {
                            let soil: Fx = placement::covered(Farm, t, 0).map(|t| map.tile(t).soil).sum();
                            -Fx::from_num(farming::WHEAT.cap(soil / 16)) * 100 / (Fx::from_num(75) + depot(p) * 4)
                        }
                        // The first store goes to the woods, the next to the fields.
                        Store if nth % 2 == 1 && dist(heart, home) > 12 => dist(heart, p),
                        Store => walk(&timber) + from_home / 8,
                        Camp => {
                            let near = |r: &&V2| dist2(**r, p) < fx!("64");
                            let rich: i32 = rock.iter().filter(near).take(12).map(|r| 100 + prospect::vein_pct(&map, NodeKind::Stone, Tile::under(*r))).sum();
                            from_home / 3 - Fx::from_num(rich) / 40
                        }
                        Mill => depot(p) * 2 + dist(heart, p) - Fx::from_num(prospect::wind_pct(&map, p)) / 3,
                        Bakery => depot(p) + dist(square, p) + near(of(Mill).nth(nth as usize), p) / 2,
                        // In a store's yard, and far from anybody's window.
                        Smithy => {
                            let homes = of(House).chain(of(Bakery)).map(|h| dist(h, p)).min().unwrap_or(fx!("20"));
                            depot(p) * 3 + (fx!("9") - homes).max(Fx::ZERO) * 3 + from_home / 4
                        }
                        House => ring(square, 2) + smoky(p) + depot(p) / 8,
                        Well | Shrine | Market => dist(square, p) + smoky(p),
                        _ => from_home + Fx::from_num(6),
                    }
                }
            }
        };
        let mut spots: Vec<(Fx, Tile)> = Vec::new();
        let k = Tile::under(home);
        for dy in -40..=40 {
            for dx in -40..=40 {
                let t = k.step(dx, dy);
                spots.push((score(placement::centre(kind, t, 0), t), t));
            }
        }
        spots.sort_unstable();
        let works = w.resource::<Works>();
        // A street's width between neighbours.
        let roomy = |t: Tile| {
            let (sx, sy) = structure_def(kind).size;
            (-1..=sx).all(|x| {
                (-1..=sy).all(|y| {
                    let s = t.step(x, y);
                    works.cell(s).is_none_or(|c| c.kind == Road) && works.plan(self.player, s).is_none()
                })
            })
        };
        spots.into_iter().map(|s| s.1).find(|&t| roomy(t) && commands::check_build(w, self.player, kind, t, 0).is_ok())
    }
}

impl Steward {
    /// A street from every place that is walked to, to the nearest one before it.
    fn pave(&mut self, w: &mut World, mine: &[(u64, Building)]) {
        if self.done < 14 || get::<Treasury>(w, self.player).unwrap().0.get(Good::Stone) < 60 {
            return;
        }
        let hub = |b: &Building| b.standing() && matches!(b.kind, Keep | Store | Camp | Mill | Bakery | Smithy);
        let hubs: Vec<&(u64, Building)> = mine.iter().filter(|b| hub(&b.1)).collect();
        let Some(new) = hubs.iter().find(|b| b.1.kind != Keep && !self.paved.contains(&b.0)) else { return };
        self.paved.push(new.0);
        let goal = hubs.iter().filter(|b| b.0 != new.0 && (b.1.kind == Keep || self.paved.contains(&b.0)));
        let goals: Vec<Tile> = goal.flat_map(|b| placement::border(b.1.kind, b.1.at, b.1.facing)).collect();
        if let Some(corners) = street(w, self.player, &placement::border(new.1.kind, new.1.at, new.1.facing), &goals) {
            give(w, self.player, PlayerCommand::Draw { kind: Road, corners, thick: 1, level: 1, towers: false });
        }
    }

    /// Where four fields would find the best soil without going too far.
    fn choose_heart(&mut self, w: &World) {
        let map = w.resource::<Map>();
        let keep = map.seats()[0].keep;
        let near = w.try_query::<(&GameId, &Building, &Owner)>();
        let keep = near
            .and_then(|mut q| q.iter(w).find(|(_, b, o)| o.0 == self.player && b.kind == Keep).map(|b| Tile::under(b.1.centre())))
            .unwrap_or(keep);
        let worth = |c: Tile| {
            let mut soil: Vec<Fx> = (-7..=7)
                .flat_map(|y| (-7..=7).map(move |x| c.step(x, y)))
                .filter(|&t| map.contains(t) && map.buildable(t))
                .map(|t| map.tile(t).soil)
                .collect();
            soil.sort_unstable_by_key(|s| std::cmp::Reverse(*s));
            let best = soil.len().min(80);
            let mean = soil[..best].iter().sum::<Fx>() / 80;
            Fx::from_num(farming::WHEAT.cap(mean)) - dist(c.centre(), keep.centre()) * 3
        };
        let reach = map.connected(Domain::Land, keep.centre(), keep.centre());
        self.heart = (-6..=6)
            .flat_map(|y| (-6..=6).map(move |x| keep.step(x * 4, y * 4)))
            .filter(|&c| reach && map.contains(c) && map.region(Domain::Land, c.centre()) == map.region(Domain::Land, keep.step(3, 3).centre()))
            .max_by_key(|&c| (worth(c), std::cmp::Reverse(c)))
            .map(Tile::centre);
    }
}

/// The cheapest line of paving between two places, as its corners.
fn street(w: &World, player: u64, from: &[Tile], to: &[Tile]) -> Option<Vec<Tile>> {
    use std::cmp::Reverse;
    let (map, works) = (w.resource::<Map>(), w.resource::<Works>());
    let price = |t: Tile| match works.cell(t) {
        Some(c) if c.kind == Road => Some(1),
        Some(_) => None,
        None => map.buildable(t).then(|| if works.plan(player, t).is_some() { 9 } else { 4 }),
    };
    let mut best = std::collections::BTreeMap::new();
    let mut open = std::collections::BinaryHeap::new();
    for &t in from.iter().filter(|&&t| price(t).is_some()) {
        open.push(Reverse((0, t, 4usize, t)));
    }
    while let Some(Reverse((d, t, way, back))) = open.pop() {
        if best.contains_key(&(t, way)) || d > 260 {
            continue;
        }
        best.insert((t, way), (back, d));
        if to.contains(&t) {
            let mut line = vec![t];
            let mut here = (t, way);
            while here.1 != 4 {
                let back = best[&here].0;
                let turned = (0..5).filter(|w| best.contains_key(&(back, *w))).min_by_key(|&w| {
                    best[&(back, w)].1 + if w == here.1 || w == 4 { 0 } else { 3 }
                })?;
                if turned != here.1 {
                    line.push(back);
                }
                here = (back, turned);
            }
            return (line.len() <= placement::LINE_CORNERS).then_some(line);
        }
        for (n, (dx, dy)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
            let next = t.step(dx, dy);
            if let Some(p) = price(next) {
                open.push(Reverse((d + p + if way == n || way == 4 { 0 } else { 3 }, next, n, t)));
            }
        }
    }
    None
}

pub fn give(w: &mut World, player: u64, c: PlayerCommand) {
    w.resource_mut::<CommandQueue>().0.push((player, c));
}

pub fn begin(map: std::sync::Arc<GameMap>, players: u64) -> bevy_app::App {
    let mut app = bevy_app::App::new();
    app.add_plugins(SimPlugin);
    let seats = (1..=players)
        .map(|player| SeatSetup {
            player,
            name: format!("Salama {player}"),
            faction: if player % 2 == 1 { Faction::Crusader } else { Faction::Ayyubid },
            team: ((player - 1) % 4) as u8,
            control: Control::Human,
        })
        .collect();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    app.insert_resource(Map(map));
    give(app.world_mut(), 0, PlayerCommand::Begin(setup));
    step(app.world_mut());
    app
}

/// Watches every settler for the one thing that must never happen: standing
/// still, not at work, and not saying why.
#[derive(Default)]
pub struct Watch {
    last: std::collections::BTreeMap<u64, (V2, u64)>,
    /// Longest anybody stood so, in ticks.
    pub worst: u64,
    pub who: String,
    /// People at rest for a stated reason, summed over the looks taken.
    pub resting: std::collections::BTreeMap<String, u64>,
    pub looks: u64,
    loads: std::collections::BTreeMap<u64, u64>,
    /// Longest anybody had something on his shoulder, in ticks.
    pub carried: u64,
    pub carrier: String,
    rests: std::collections::BTreeMap<u64, (String, u64)>,
    /// Longest rest for one reason, in seconds, by reason.
    pub rested: std::collections::BTreeMap<String, u64>,
    trades: std::collections::BTreeMap<u64, Calling>,
    /// Times anybody was given another calling.
    pub switched: u64,
    /// By calling: looks at work, on the road, at rest.
    pub spent: [[u64; 3]; 5],
}

impl Watch {
    /// Call after a work tick.
    pub fn look(&mut self, w: &mut World) {
        let now = w.resource::<Tick>().0;
        let mut seen = std::collections::BTreeMap::new();
        for (id, b, s) in w.query_filtered::<(&GameId, &Body, &Settler), Without<Housed>>().iter(w) {
            self.looks += 1;
            self.switched += u64::from(self.trades.insert(id.0, s.calling).is_some_and(|c| c != s.calling));
            let how = if s.wait.is_some() || s.errand == Errand::Idle { 2 } else { usize::from(s.errand != Errand::Working) };
            self.spent[s.calling as usize][how] += 1;
            if let Some(why) = s.wait {
                let name = format!("{why:?}");
                let name = name.split('(').next().unwrap().to_string();
                *self.resting.entry(name.clone()).or_default() += 1;
                let rest = self.rests.entry(id.0).or_insert((name.clone(), now));
                if rest.0 != name {
                    *rest = (name.clone(), now);
                }
                let longest = self.rested.entry(name).or_default();
                *longest = (*longest).max((now - rest.1) / TICKS_PER_SECOND);
            } else {
                self.rests.remove(&id.0);
            }
            if s.load.is_some() {
                let since = *self.loads.entry(id.0).or_insert(now);
                if now - since > self.carried {
                    self.carried = now - since;
                    self.carrier = format!(" {} at {:?}: {s:?}", id.0, Tile::under(b.pos));
                }
            } else {
                self.loads.remove(&id.0);
            }
            let since = match self.last.get(&id.0) {
                Some(&(at, since)) if at == b.pos && s.errand != Errand::Working && s.wait.is_none() => since,
                _ => now,
            };
            if now - since > self.worst {
                self.worst = now - since;
                self.who = format!("{} at {:?}: {s:?}", id.0, Tile::under(b.pos));
            }
            seen.insert(id.0, (b.pos, since));
        }
        self.last = seen;
    }
}

/// Whether goods were sold between two looks at the prices.
pub fn sells(before: &market::Prices, after: &market::Prices) -> bool {
    before.0.iter().zip(after.0).any(|(b, a)| a < *b && *b <= market::PAR)
}
