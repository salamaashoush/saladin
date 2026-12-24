//! A steward who raises the same town in the same order and differs only in
//! where he puts things. The example measures him and the tests watch him.

use bevy_ecs::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Everything flung to the edges, each step far from the next.
    Poor,
    /// The first place that fits beside the Keep, as a beginner clicks.
    Plain,
    /// Stores at the work, the chain door to door, houses round the bakery.
    Fine,
}

pub const ALL: [Layout; 3] = [Layout::Poor, Layout::Plain, Layout::Fine];

use BuildingKind::*;
const ORDER: [BuildingKind; 25] = [
    Farm, House, Store, House, Camp, Farm, Barracks, House, Mill, Bakery, House, Farm, Smithy, House, House, Farm, Shrine,
    House, Market, House, Farm, House, House, Farm, House,
];

pub struct Steward {
    pub player: u64,
    pub layout: Layout,
    /// Orders placed so far.
    pub done: usize,
    pub refused: usize,
    paved: bool,
}


impl Steward {
    pub fn new(player: u64, layout: Layout) -> Steward {
        Steward { player, layout, done: 0, refused: 0, paved: false }
    }

    /// Looks up once a second and gives at most a few orders.
    pub fn think(&mut self, w: &mut World) {
        if !w.resource::<Tick>().0.is_multiple_of(20) {
            return;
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
        let hands_full = 2 + stock.get(Good::Wood).max(0) as usize / 250;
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
        if self.layout == Layout::Fine && !self.paved && let Some(line) = street(&mine) {
            self.paved = true;
            for corners in line {
                give(w, me, PlayerCommand::Draw { kind: Road, corners, thick: 1, level: 1 });
            }
        }
        // What the stores cannot hold much more of is sold for what is scarce.
        if mine.iter().any(|b| b.1.kind == Market && b.1.standing()) && stock.get(Good::Gold) < 150 {
            for good in [Good::Wood, Good::Food] {
                if stock.get(good) > 450 {
                    give(w, me, PlayerCommand::Trade { sell: good, amount: 50, buy: Good::Gold });
                }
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
        const MORE: [BuildingKind; 9] = [Mill, House, Bakery, Farm, House, Smithy, House, Barracks, Farm];
        ORDER.get(self.done).or(MORE.get((self.done - ORDER.len().min(self.done)) % MORE.len())).copied()
    }

    fn site(&self, w: &mut World, kind: BuildingKind, mine: &[(u64, Building)]) -> Option<Tile> {
        let map = w.resource::<Map>().clone();
        let of = |k: BuildingKind| mine.iter().filter(move |b| b.1.kind == k).map(|b| b.1.centre());
        let home = of(Keep).next()?;
        let near = |to: Option<V2>, p: V2| to.map_or(Fx::ZERO, |t| dist(t, p));
        let timber: Vec<V2> =
            map.nodes().iter().filter(|n| n.kind == NodeKind::Timber && dist2(n.pos, home) < fx!("900")).map(|n| n.pos).collect();
        let rock: Vec<V2> = map
            .nodes()
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Iron | NodeKind::Stone | NodeKind::Gold) && dist2(n.pos, home) < fx!("1600"))
            .map(|n| n.pos)
            .collect();
        let nth = of(kind).count() as i32;
        let score = |p: V2, t: Tile| -> Fx {
            let from_home = dist(p, home);
            match self.layout {
                Layout::Plain => from_home,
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
                Layout::Fine => {
                    // How far the carriers of a trade would walk to a store here.
                    let walk = |all: &[V2]| {
                        let mut d: Vec<Fx> = all.iter().map(|n| dist(*n, p)).collect();
                        d.sort_unstable();
                        d.truncate(12);
                        let n = d.len().max(1) as i64;
                        d.into_iter().sum::<Fx>() / n
                    };
                    match kind {
                        Farm => {
                            let depot = of(Keep).chain(of(Store)).chain(of(Camp)).map(|s| dist(s, p)).min().unwrap_or(from_home);
                            depot - Fx::from_num(farming::sheaf(farming::field_cap(map.tile(t.step(2, 2)).soil)))
                        }
                        Store => walk(&timber) + from_home / 8,
                        Camp => walk(&rock) + from_home / 8,
                        Mill => near(of(Farm).next(), p) + near(of(Farm).nth(1), p) + from_home,
                        Bakery => near(of(Mill).nth(nth as usize), p) * 2 + from_home,
                        Smithy => from_home,
                        House => near(of(Bakery).next().or(Some(home)), p) + from_home / 2,
                        Shrine | Market => near(of(Bakery).next(), p) + from_home / 2,
                        _ => from_home + Fx::from_num(6),
                    }
                }
            }
        };
        let mut spots: Vec<(Fx, Tile)> = Vec::new();
        let k = Tile::under(home);
        for dy in -30..=30 {
            for dx in -30..=30 {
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

/// Paving from the bakery to the Keep and from the mill to the bakery, once all stand.
fn street(mine: &[(u64, Building)]) -> Option<Vec<Vec<Tile>>> {
    let of = |k| mine.iter().find(|b: &&(u64, Building)| b.1.kind == k && b.1.standing()).map(|b| b.1.at.step(-1, -1));
    let (keep, mill, bakery) = (of(Keep)?, of(Mill)?, of(Bakery)?);
    Some(vec![vec![bakery, Tile::new(keep.tx, bakery.ty), keep], vec![mill, Tile::new(bakery.tx, mill.ty), bakery]])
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
