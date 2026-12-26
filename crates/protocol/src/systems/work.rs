//! What every townsman does with his next fifth of a second. The board shares
//! people out among the callings; each then finds his own place, does the work
//! and carries the result where it is wanted. Nobody rests without a `Wait`.

use crate::works::Cell;
use crate::*;
use bevy_platform::collections::HashMap;
use std::collections::VecDeque;
use saladin_sim::farming::{Husbandry, REAP_SECS, WHEAT, husbandry};
use saladin_sim::mood::{DISHES, Dish};
use saladin_sim::fishing::{self, Chart};
use saladin_sim::flow::{Aim, Dread, Flow, PAVED, Piece, TILE, Walk};
use saladin_sim::labour::*;
use saladin_sim::structures::{Footing, Pen, Recipe};
use saladin_sim::{
    BuildState, BuildingKind, Domain, Fx, Good, Goods, NodeKind, Role, Tile, company_def, dist2, fx, hash2_u32, placement, prospect,
};

pub(super) const WORK_DT: Fx = fx!("0.2");
const PER_SEC: u16 = 5;
/// Work ticks before somebody who found nothing looks again.
const LOOK_AGAIN: u16 = PER_SEC;
/// Work ticks between two looks at the whole board.
const BOARD: u64 = 5;
const TEND_SECS: u16 = 8;
/// Loads of each good that must lie ready before a building is begun.
const FIRST_LOADS: i32 = 5;
/// Tiles looked at each tick for ways not asked for yet.
const LOOK_AHEAD: u32 = 3000;
/// Stores a digger is likely to weigh against each other when he comes home.
const STORES_WEIGHED: usize = 3;
/// Realms take turns, a quarter of them each tick.
const QUARTERS: usize = 4;
/// Grain a town keeps for each mill; what comes in beyond it is eaten as it is.
const GRAIN_FOR_MILL: i32 = 100;
/// A workshop in need is worth this much further walk than a store.
const STRAIGHT_TO_SHOP: u32 = 8 * TILE;
/// The longest way to a deposit worth going, in tiles. One across the river may
/// be near and yet an hour's walk off.
const WORTH_GOING: u32 = 60 * TILE;
/// Deposits compared by the true length of the way.
const LOOK_AT: usize = 12;
/// Builders keep this far from an enemy.
const DANGER: Fx = fx!("14");
/// Whoever sees a horseman this near runs, in half tiles as the enemy walks.
const FLEE: u8 = 36;
/// Nobody goes to work nearer to the enemy than this.
const WARY: u8 = 44;
/// Men on foot may come this much nearer.
const AFOOT: u8 = 12;
/// Work ticks everybody stays away after the enemy has gone.
const HIDE: u16 = 5 * PER_SEC;
/// Fear lends legs.
const RUN: Fx = fx!("1.3");
/// Enemies further from a town than a cell of this many tiles or the next do
/// not concern it.
const CELL: i32 = 24;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(work.in_set(SimSet::Work));
}

/// Where one walks to.
#[derive(Clone, Copy)]
pub(super) enum Dest {
    Piece(u64, Building),
    Spot(u64, Tile),
}

impl Dest {
    fn id(&self) -> u64 {
        match *self {
            Dest::Piece(id, _) | Dest::Spot(id, _) => id,
        }
    }

    /// The tiles it can be worked from.
    pub fn goals(&self, out: &mut Vec<Tile>) {
        match *self {
            Dest::Piece(_, b) if matches!(b.def().footing, Footing::Open | Footing::Trench) => out.extend(b.tiles()),
            // A wall is reached across its neighbours, or the middle of a thick
            // one could never be finished.
            Dest::Piece(_, b) if b.def().pen == Pen::Line => {
                out.extend((-2..=2).flat_map(|y| (-2..=2).map(move |x| b.at.step(x, y))).filter(|&t| t != b.at));
            }
            Dest::Piece(_, b) => out.extend(placement::border(b.kind, b.at, b.facing)),
            Dest::Spot(_, t) => {
                out.extend([t, t.step(1, 0), t.step(-1, 0), t.step(0, 1), t.step(0, -1)]);
            }
        }
    }
}

pub(super) struct Lord {
    pub id: u64,
    pub entity: Entity,
    pub team: u8,
    pub goods: Goods,
    before: Goods,
    pub policy: Policy,
    /// Hundredths added to everybody's pace by the mood of the town.
    pace: i32,
    prices: Prices,
    /// Dishes that came in this tick.
    served: [bool; DISHES],
    /// A great smithy forges mail for whoever is raised.
    pub mail: bool,
    pub room: i32,
    /// A mill and a bakery both stand and work, so grain is worth keeping.
    bread: bool,
    mills: i32,
    farmers: i32,
    farms: i32,
    gathered: u64,
    pub people: i32,
    /// Units promised to works begun or next in line.
    pub promised: Goods,
}

impl Lord {
    fn serve(&mut self, dish: Dish) {
        self.served[dish as usize] = true;
    }

    pub fn full(&self, good: Good) -> bool {
        good != Good::Gold && self.goods.get(good) >= self.room
    }

    /// A share of `places` that falls to nothing as the stores fill, so people
    /// leave a glut one by one instead of all at once and back again.
    fn headroom(&self, good: Good, places: i32) -> i32 {
        if good == Good::Gold {
            return places;
        }
        let tenth = (self.room / 10).max(1);
        let free = (self.room - self.goods.get(good)).clamp(0, tenth);
        (places * free + tenth - 1) / tenth
    }
}

pub(super) struct Place {
    pub id: u64,
    pub entity: Entity,
    pub lord: usize,
    pub b: Building,
    pub hp: Health,
    /// Neither burning nor lately struck, so it may be mended.
    calm: bool,
    pub raising: Option<Raising>,
    pub shop: Option<Workshop>,
    pub field: Option<Field>,
    pub yard: bool,
    /// People whose trade is here.
    pub hands: u8,
    /// People sent to raise or mend it, and those at it this moment.
    builders: u8,
    pub crew: i32,
    /// Hundredths added to its pace by where it stands.
    lie: i32,
    /// Its seep has run out, or the schools it fishes are thin and no boat is out.
    dry: bool,
    /// Where its boats lie, and the nets its schools can spare now.
    berth: Option<Tile>,
    nets: i32,
    /// The enemy can walk to every side of it in no time.
    pub feared: bool,
    /// Somebody is at the millstone, the oven or the anvil.
    busy: bool,
    /// Loads on their way here.
    pub coming: Goods,
    /// Its turn has come and it can be reached.
    pub open: bool,
    pub lacks: Option<Wait>,
    pub changed: bool,
}

impl Place {
    pub fn dest(&self) -> Dest {
        Dest::Piece(self.id, self.b)
    }

    /// Goods and labour of the work under way.
    pub fn job(&self) -> (Goods, Fx) {
        if self.b.standing() { work_to_raise(self.b.kind, self.b.level + 1) } else { work_of(self.b.kind, self.b.level) }
    }

    /// What has neither arrived nor set out.
    fn missing(&self) -> Goods {
        let Some(r) = &self.raising else { return Goods::NONE };
        let mut out = self.job().0;
        for (n, have) in out.0.iter_mut().zip(r.paid.0.iter().zip(self.coming.0)) {
            *n = (*n - have.0 - have.1).max(0);
        }
        out
    }

    /// Labour the materials on the spot allow, still to be done.
    pub fn labour_ready(&self) -> Fx {
        let Some(r) = &self.raising else { return Fx::ZERO };
        let (price, secs) = self.job();
        let (all, here): (i32, i32) = (price.0.iter().sum(), r.paid.0.iter().sum());
        let share = if all == 0 { Fx::ONE } else { Fx::from_num(here) / Fx::from_num(all) };
        (secs * share.min(Fx::ONE) - r.done).max(Fx::ZERO)
    }

    /// What grows here, and how it stands.
    fn crop(&self) -> Option<(&'static Husbandry, Field)> {
        husbandry(self.b.kind).zip(self.field)
    }

    /// People its crop can use now.
    fn field_hands(&self) -> u8 {
        self.crop().map_or(0, |(crop, f)| crop.hands(f.ripe))
    }

    fn elbow_room(&self) -> u8 {
        saladin_sim::labour::elbow_room(self.b.kind)
    }

    pub fn damaged(&self) -> bool {
        self.b.standing() && self.raising.is_none() && self.hp.hp < self.hp.max
    }

    fn recipe(&self) -> Option<&'static Recipe> {
        self.b.def().recipe.as_ref()
    }

    /// Room for more of an ingredient.
    fn wants(&self, good: Good) -> i32 {
        match (self.recipe(), &self.shop) {
            (Some(r), Some(s)) if self.b.standing() && !s.paused => {
                r.takes.get(good) * SHOP_TURNS * 2 - s.input.get(good) - self.coming.get(good)
            }
            _ => 0,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Hand {
    pub id: u64,
    pub entity: Entity,
    pub lord: usize,
    pub body: Body,
    pub s: Settler,
    pub host: u64,
    was: (Body, Settler),
}

/// How far from the nearest store as the crow flies, which node, and where.
type Deposit = (Fx, u64, Tile);

#[derive(Clone, Copy)]
struct School {
    id: u64,
    at: Tile,
    left: i32,
    cap: i32,
}

/// Everything the town systems share within one tick. Read afresh every time, so
/// it is no more state than a local variable; it is kept only for its buffers.
#[derive(Resource, Default)]
pub(super) struct Town {
    pub flow: Flow,
    works: Option<u32>,
    quarter: usize,
    /// Ways somebody has just set out on, and the tick he will ask for them.
    wishes: VecDeque<(u64, Aim, Dest, Tile)>,
    /// Every store of every realm, by whose turn it is.
    depots: [Vec<(Aim, Dest)>; QUARTERS],
    /// The buildings somebody is walking to, likewise.
    walked: [Vec<(Aim, Dest)>; QUARTERS],
    /// Whose ways are looked at next.
    ahead: usize,
    pub lords: Vec<Lord>,
    /// By id.
    pub places: Vec<Place>,
    /// Lord and place.
    stores: Vec<(usize, usize)>,
    pub hands: Vec<Hand>,
    /// Deposits in reach of a store, by lord and kind, gathered when first asked for.
    near: Vec<(usize, NodeKind, Vec<Deposit>)>,
    /// What lies in reach of a store with no way to it, by lord. For the ledger
    /// only: people out of work move on to another calling and forget.
    cut_off: Vec<(u64, NodeKind)>,
    at_node: HashMap<u64, u8>,
    /// Team, whether on foot, and where.
    foes: Vec<(u8, bool, V2)>,
    /// Every ship afloat: team and where.
    ships: Vec<(u8, V2)>,
    /// Every school, once somebody could fish it.
    schools: Vec<School>,
    /// Ways over the water by the tile they lead to, and the map they are of.
    charts: HashMap<Tile, Chart>,
    charted: u64,
    /// How near the enemy is, one for each lord.
    dread: Vec<Dread>,
    /// Every realm, whoever's turn it is.
    teams: Vec<(u64, u8)>,
}

/// The other quarters of the realms as they were left. Each realm has its turn
/// every fourth tick, so that no tick bears them all.
#[derive(Resource, Default)]
pub(super) struct Shelf([Town; QUARTERS]);

/// The town whose turn it is, with the ways everybody shares.
fn turn(world: &mut World, tick: u64) -> Town {
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
    let mut shelf = world.remove_resource::<Shelf>().unwrap_or_default();
    let (flow, works) = (std::mem::take(&mut town.flow), town.works);
    let ahead = (std::mem::take(&mut town.wishes), std::mem::take(&mut town.depots), std::mem::take(&mut town.walked));
    let was = town.quarter;
    std::mem::swap(&mut town, &mut shelf.0[was]);
    let quarter = (tick % QUARTERS as u64) as usize;
    std::mem::swap(&mut town, &mut shelf.0[quarter]);
    (town.flow, town.works, town.quarter) = (flow, works, quarter);
    (town.wishes, town.depots, town.walked) = ahead;
    world.insert_resource(shelf);
    town
}

pub(super) fn work(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let tick = world.resource::<Tick>().0;
    let mut town = turn(world, tick);
    town.read(world, &map, tick);
    town.queue_works(&map);
    for l in 0..town.lords.len() {
        if (tick / 4 + town.lords[l].id).is_multiple_of(BOARD) {
            town.board(world, &map, l);
        }
    }
    for n in 0..town.hands.len() {
        let mut h = town.hands[n];
        town.act(world, &map, tick, &mut h);
        town.hands[n] = h;
    }
    town.write(world);
    town.look_ahead(world, &map);
    world.insert_resource(town);
}

fn piece_of(c: &Cell) -> Piece {
    match (c.state, c.footing()) {
        (BuildState::Rubble, _) => Piece::Rubble,
        (BuildState::Blueprint | BuildState::Rising, _) => Piece::Open,
        (_, Footing::Open) if c.kind == BuildingKind::Road => Piece::Road,
        (_, Footing::Open) => Piece::Open,
        (_, Footing::Trench) => Piece::Ditch,
        (_, Footing::Gate(_)) => Piece::Gate { team: c.team, open: c.open },
        _ => Piece::Solid,
    }
}

impl Town {
    /// Search the ways that will be asked for, a little every tick, so that no
    /// tick has to find a long one all at once.
    fn look_ahead(&mut self, world: &World, map: &Map) {
        let mut steps = LOOK_AHEAD.saturating_sub(self.flow.worked);
        let now = world.resource::<Tick>().0;
        for n in 0..self.hands.len() {
            let h = &self.hands[n];
            if h.s.errand == h.was.1.errand && h.s.work == h.was.1.work {
                continue;
            }
            let to = match h.s.errand {
                Errand::ToWork => h.s.work,
                Errand::Fetching { from, .. } => from,
                Errand::Hauling { to } => to,
                _ => continue,
            };
            let dest = match self.place(to) {
                Some(p) => self.places[p].dest(),
                None => match get::<Node>(world, to) {
                    Some(n) => Dest::Spot(to, Tile::under(n.at)),
                    None => continue,
                },
            };
            let aim = Aim { team: self.lords[h.lord].team, place: to, service: false };
            let from = Tile::under(h.body.pos);
            // He will want a store as soon as he has dug something up.
            if let Dest::Spot(_, at) = dest {
                let mut near: Vec<(Fx, usize)> = self
                    .stores
                    .iter()
                    .filter(|s| s.0 == h.lord && !self.places[s.1].feared)
                    .map(|s| (dist2(self.places[s.1].b.centre(), at.centre()), s.1))
                    .collect();
                near.sort_unstable();
                for (_, store) in near.into_iter().take(STORES_WEIGHED) {
                    let home = Aim { place: self.places[store].id, ..aim };
                    self.wishes.push_back((now + 10 * TICKS_PER_SECOND, home, self.places[store].dest(), at));
                }
            }
            self.wishes.push_front((now + QUARTERS as u64, aim, dest, from));
        }
        while let Some(&(until, aim, dest, from)) = self.wishes.front() {
            let due = now < until && self.flow.walkable(aim.team, from);
            if due && !self.flow.foresee(map, aim, |g| dest.goals(g), Some(from), WORTH_GOING, &mut steps) {
                return;
            }
            self.wishes.pop_front();
        }
        let stores = self.stores.iter().map(|&(l, s)| {
            let p = &self.places[s];
            (Aim { team: self.lords[l].team, place: p.id, service: false }, p.dest())
        });
        self.depots[self.quarter].clear();
        self.depots[self.quarter].extend(stores);
        // People on the way will ask again next turn, and what was built since
        // may have changed every way there is.
        let mut walked = std::mem::take(&mut self.walked[self.quarter]);
        walked.clear();
        for h in &self.hands {
            let to = match h.s.errand {
                Errand::ToWork => h.s.work,
                Errand::Fetching { from, .. } => from,
                Errand::Hauling { to } => to,
                _ => continue,
            };
            if let Some(p) = self.place(to) {
                walked.push((Aim { team: self.lords[h.lord].team, place: to, service: false }, self.places[p].dest()));
            }
        }
        walked.sort_unstable_by_key(|w| w.0.place);
        walked.dedup_by_key(|w| w.0.place);
        self.walked[self.quarter] = walked;
        // Whose turn is next comes first.
        for q in 1..=QUARTERS {
            for &(aim, dest) in &self.walked[(self.quarter + q) % QUARTERS] {
                self.flow.foresee(map, aim, |g| dest.goals(g), None, 0, &mut steps);
            }
            if steps == 0 {
                return;
            }
        }
        for q in 1..=QUARTERS {
            for &(aim, dest) in &self.depots[(self.quarter + q) % QUARTERS] {
                if !self.flow.foresee(map, aim, |g| dest.goals(g), None, WORTH_GOING, &mut steps) {
                    return;
                }
            }
        }
        for n in 0..self.places.len() {
            let p = &self.places[(n + self.ahead) % self.places.len()];
            let visited = p.raising.is_some() || p.shop.is_some() || p.field.is_some() || p.yard;
            if p.b.def().pen == Pen::Line || !visited {
                continue;
            }
            let aim = Aim { team: self.lords[p.lord].team, place: p.id, service: false };
            let dest = p.dest();
            if !self.flow.foresee(map, aim, |g| dest.goals(g), None, WORTH_GOING, &mut steps) {
                self.ahead = (n + self.ahead) % self.places.len();
                break;
            }
        }
    }

    fn read(&mut self, world: &mut World, map: &Map, tick: u64) {
        self.flow.tread(map, tick);
        self.lords.clear();
        self.places.clear();
        self.stores.clear();
        self.hands.clear();
        self.at_node.clear();
        self.foes.clear();
        self.ships.clear();
        self.near.clear();
        let mood_on = world.resource::<Match>().rules.has(Rules::MOOD);
        self.teams.clear();
        self.teams.extend(world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team)));
        self.teams.sort_unstable();
        type Seat<'a> = (&'a GameId, Entity, &'a Realm, &'a Treasury, &'a Policy, &'a Mood, &'a Prices);
        for (id, entity, r, t, p, m, prices) in world.query::<Seat>().iter(world) {
            let rank = self.teams.iter().position(|t| t.0 == id.0);
            if rank.is_none_or(|r| r % QUARTERS != self.quarter) {
                continue;
            }
            self.lords.push(Lord {
                id: id.0,
                entity,
                team: r.team,
                goods: t.0,
                before: t.0,
                policy: *p,
                pace: if mood_on { saladin_sim::mood::pace_pct(m.0) } else { 0 },
                prices: *prices,
                served: [false; DISHES],
                mail: false,
                room: 0,
                bread: false,
                mills: 0,
                farmers: 0,
                farms: 0,
                gathered: 0,
                people: 0,
                promised: Goods::NONE,
            });
        }
        self.lords.sort_unstable_by_key(|l| l.id);
        let works = world.resource::<Works>();
        if self.works != Some(works.version) {
            self.works = Some(works.version);
            self.flow.rebuild(works.taken().map(|(t, c)| (t, piece_of(c))));
        }
        type Row<'a> = (
            (&'a GameId, Entity, &'a Owner, &'a Building, &'a Health),
            (Option<&'a Raising>, Option<&'a Workshop>, Option<&'a Field>, Has<Yard>),
            (Option<&'a Struck>, Has<Burning>),
        );
        let tick = world.resource::<Tick>().0;
        for ((id, entity, o, b, hp), (raising, shop, field, yard), (struck, burning)) in world.query::<Row>().iter(world) {
            let Some(lord) = self.lords.iter().position(|l| l.id == o.0) else { continue };
            let quiet = b.def().pen == Pen::Line && raising.is_none() && hp.hp >= hp.max;
            if quiet || b.state == BuildState::Rubble {
                continue;
            }
            self.places.push(Place {
                id: id.0,
                entity,
                lord,
                b: *b,
                hp: *hp,
                calm: super::castle::calm(tick, struck, burning),
                raising: raising.cloned(),
                shop: shop.copied(),
                field: field.copied(),
                yard,
                hands: 0,
                builders: 0,
                crew: 0,
                lie: 0,
                dry: false,
                berth: None,
                nets: 0,
                feared: false,
                busy: false,
                coming: Goods::NONE,
                open: false,
                lacks: None,
                changed: false,
            });
        }
        self.places.sort_unstable_by_key(|p| p.id);
        for (n, p) in self.places.iter().enumerate().filter(|(_, p)| p.b.standing()) {
            let lord = &mut self.lords[p.lord];
            if p.b.def().store {
                self.stores.push((p.lord, n));
                lord.room += room_in(p.b.kind, p.b.level);
            }
            lord.farms += i32::from(p.b.kind == BuildingKind::Farm);
            lord.mail |= p.b.kind == BuildingKind::Smithy && p.b.level > 1;
            lord.mills += i32::from(p.b.kind == BuildingKind::Mill && p.shop.is_some_and(|s| !s.paused));
            lord.bread |= p.b.kind == BuildingKind::Bakery && p.shop.is_some_and(|s| !s.paused);
        }
        for l in &mut self.lords {
            l.bread &= l.mills > 0;
        }
        for n in 0..self.places.len() {
            let Place { lord, b, shop: Some(_), .. } = self.places[n] else { continue };
            let spot = |b: &Building| (b.kind, b.at, b.facing);
            let yard = self.stores.iter().any(|s| s.0 == lord && prospect::one_yard(spot(&b), spot(&self.places[s.1].b)));
            let wind = if b.kind == BuildingKind::Mill { prospect::wind_pct(map, b.centre()) } else { 0 };
            self.places[n].lie = wind + if yard { prospect::YARD_PCT } else { 0 };
            self.places[n].dry = b.kind == BuildingKind::PitchWorks && Self::fullest_seep(world, &b).is_none();
        }
        for (id, entity, o, b, s, h) in
            world.query::<(&GameId, Entity, &Owner, &Body, &Settler, Option<&Housed>)>().iter(world)
        {
            let Some(lord) = self.lords.iter().position(|l| l.id == o.0) else {
                if s.work != 0 {
                    *self.at_node.entry(s.work).or_default() += 1;
                }
                continue;
            };
            self.hands.push(Hand { id: id.0, entity, lord, body: *b, s: *s, host: h.map_or(0, |h| h.host), was: (*b, *s) });
        }
        self.hands.sort_unstable_by_key(|h| h.id);
        for n in 0..self.hands.len() {
            let h = self.hands[n];
            self.lords[h.lord].people += 1;
            self.count(&h, 1);
            match (h.s.errand, h.s.load) {
                (Errand::Hauling { to }, Some((good, n))) => self.promise(&h, to, good, n),
                (Errand::Fetching { good, .. }, _) => self.promise(&h, h.s.work, good, CART),
                _ => {}
            }
        }
        let mut all = world.query_filtered::<(&Owner, &Body, &Soldier), Without<Housed>>();
        for (o, b, s) in all.iter(world) {
            let team = self.teams.iter().find(|t| t.0 == o.0).map_or(works::NEUTRAL, |t| t.1);
            match company_def(s.kind).domain {
                Domain::Land => self.foes.push((team, company_def(s.kind).role != Role::Horse, b.pos)),
                Domain::Sea => self.ships.push((team, b.pos)),
            }
        }
        self.look_out(map);
        self.sound(world, map);
    }

    /// See how near the enemy is to everything and everybody.
    fn look_out(&mut self, map: &Map) {
        let mut dread = std::mem::take(&mut self.dread);
        dread.resize_with(self.lords.len(), Dread::default);
        let side = map.size() / CELL + 3;
        let cell = |p: V2| {
            let t = Tile::under(p);
            (t.ty / CELL + 1) * side + t.tx / CELL + 1
        };
        let mut home = vec![false; (side * side) as usize];
        let mut from: Vec<(u8, bool, Tile)> = Vec::new();
        for (l, d) in dread.iter_mut().enumerate() {
            d.clear();
            let team = self.lords[l].team;
            home.fill(false);
            let places = self.places.iter().filter(|p| p.lord == l).map(|p| p.b.centre());
            for p in places.chain(self.hands.iter().filter(|h| h.lord == l).map(|h| h.body.pos)) {
                home[cell(p) as usize] = true;
            }
            let near = |p: V2| {
                (-1..=1).any(|y| (-1..=1).any(|x| home.get((cell(p) + y * side + x) as usize).is_some_and(|h| *h)))
            };
            from.clear();
            let foes = self.foes.iter().filter(|f| saladin_sim::hostile(team, f.0) && near(f.2));
            from.extend(foes.map(|f| (f.0, f.1, Tile::under(f.2))));
            from.sort_unstable();
            from.dedup();
            for host in from.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
                let stand: Vec<Tile> = host.iter().map(|h| h.2).collect();
                self.flow.dread(map, host[0].0, &stand, if host[0].1 { AFOOT } else { 0 }, WARY, d);
            }
        }
        let mut sides = Vec::with_capacity(24);
        for p in self.places.iter_mut().filter(|p| !dread[p.lord].is_none()) {
            let team = self.lords[p.lord].team;
            sides.clear();
            p.dest().goals(&mut sides);
            sides.retain(|&t| self.flow.walkable(team, t));
            p.feared = !sides.is_empty() && sides.iter().all(|&t| dread[p.lord].at(t) < WARY);
        }
        self.dread = dread;
    }

    /// What there is to fish for each fishery, and whether it is safe out there.
    fn sound(&mut self, world: &mut World, map: &Map) {
        if self.charted != map.digest() {
            self.charted = map.digest();
            self.charts.clear();
        }
        self.schools.clear();
        let shore: Vec<usize> = (0..self.places.len()).filter(|&n| self.places[n].b.kind == BuildingKind::Fishery && self.places[n].b.standing()).collect();
        if shore.is_empty() {
            return;
        }
        let mut all = world.query::<(&GameId, &Node)>();
        let fish = all.iter(world).filter(|(_, n)| n.kind == NodeKind::Fish);
        self.schools.extend(fish.map(|(id, n)| School { id: id.0, at: Tile::under(n.at), left: n.left, cap: n.cap }));
        self.schools.sort_unstable_by_key(|s| s.id);
        for n in shore {
            let b = self.places[n].b;
            let Some(berth) = fishing::berth(map, placement::border(b.kind, b.at, b.facing)) else {
                self.places[n].dry = true;
                continue;
            };
            let id = self.places[n].id;
            let out = self.hands.iter().any(|h| h.s.work == id && matches!(h.s.errand, Errand::Afloat(_)));
            let nets = self.in_reach(map, n, berth).iter().map(|s| fishing::ready(s.0.left, s.0.cap)).sum();
            let threatened = self.stalked(self.places[n].lord, berth.centre());
            let p = &mut self.places[n];
            (p.berth, p.nets, p.dry) = (Some(berth), nets, nets == 0 && !out);
            p.feared |= threatened;
        }
    }

    /// Whether a hostile ship is near enough to this water to keep boats off it.
    fn stalked(&self, l: usize, at: V2) -> bool {
        let team = self.lords[l].team;
        self.ships.iter().any(|s| saladin_sim::hostile(team, s.0) && dist2(s.1, at) < fishing::SHY * fishing::SHY)
    }

    fn chart(&mut self, map: &Map, to: Tile) -> &Chart {
        self.charts.entry(to).or_insert_with(|| Chart::to(map, to))
    }

    /// The schools boats of a fishery can row to, with the length of the way.
    fn in_reach(&mut self, map: &Map, p: usize, berth: Tile) -> Vec<(School, u32)> {
        let at = self.places[p].b.centre();
        let near: Vec<School> = self.schools.iter().filter(|s| fishing::in_reach(at, s.at.centre())).copied().collect();
        let chart = self.chart(map, berth);
        near.into_iter().filter_map(|s| Some((s, chart.from(s.at)?))).collect()
    }

    /// The water beside the school that gives most for the time, clear of the
    /// boats already there.
    fn where_to_cast(&mut self, map: &Map, h: &Hand, p: usize, berth: Tile) -> Option<Tile> {
        const ROUND: [(i32, i32); 8] = [(2, 0), (0, 2), (-2, 0), (0, -2), (2, 2), (-2, 2), (-2, -2), (2, -2)];
        let schools = self.in_reach(map, p, berth);
        let taken: Vec<Tile> = self.hands.iter().filter(|o| o.id != h.id).filter_map(|o| match o.s.errand {
            Errand::Afloat(trip) if trip.leg != Leg::Home => Some(trip.cast),
            _ => None,
        }).collect();
        let beside = |s: &School, t: Tile| (s.at.tx - t.tx).abs().max((s.at.ty - t.ty).abs()) <= 2;
        let mut best: Option<(Fx, u64, Tile)> = None;
        for (s, way) in schools {
            let there = taken.iter().filter(|t| beside(&s, **t)).count() as i32;
            let left = s.left - there * fishing::FULL_NET;
            if fishing::ready(left, s.cap) == 0 || self.stalked(h.lord, s.at.centre()) {
                continue;
            }
            let gain = Fx::from_num(fishing::net(left, s.cap)) / fishing::trip_secs(way);
            if best.is_some_and(|b| gain <= b.0) {
                continue;
            }
            let chart = self.chart(map, berth);
            let clear = |t: &Tile| taken.iter().all(|o| dist2(o.centre(), t.centre()) >= fishing::ROOM * fishing::ROOM);
            let spots = ROUND.iter().map(|&(x, y)| s.at.step(x, y)).filter(clear);
            if let Some((_, t)) = spots.filter_map(|t| Some((chart.from(t)?, t))).min() {
                best = Some((gain, s.id, t));
            }
        }
        best.map(|b| b.2)
    }

    /// Into the boat and away, if there is a school worth it.
    fn put_out(&mut self, map: &Map, h: &mut Hand, p: usize) {
        if let Some(pier) = self.places[p].berth {
            let near = |o: &Hand| matches!(o.s.errand, Errand::Afloat(Voyage { leg: Leg::Out, .. })) && dist2(o.body.pos, pier.centre()) < fishing::ROOM * fishing::ROOM;
            if self.hands.iter().any(|o| o.id != h.id && near(o)) {
                return;
            }
        }
        let why = match (self.shop_waits(p), self.places[p].berth) {
            (Some(why), _) => why,
            (None, Some(pier)) => match self.where_to_cast(map, h, p, pier) {
                Some(cast) => {
                    let out = Voyage { pier, cast, leg: Leg::Out };
                    (h.s.errand, h.s.wait, h.s.timer) = (Errand::Afloat(out), None, 0);
                    h.body.pos = pier.centre();
                    // The rest of the crew sees where he is bound.
                    if let Ok(n) = self.hands.binary_search_by_key(&h.id, |o| o.id) {
                        self.hands[n] = *h;
                    }
                    return;
                }
                None => Wait::NoDeposit(NodeKind::Fish),
            },
            (None, None) => Wait::NoDeposit(NodeKind::Fish),
        };
        if h.s.pinned {
            h.s.wait = Some(why);
        } else {
            self.set_work(h, 0);
            Self::rest(h, why);
        }
    }

    /// Out, the net down and up again, and home. Nets are left behind when an
    /// enemy ship comes or the alarm is rung.
    fn afloat(&mut self, world: &mut World, map: &Map, h: &mut Hand, mut trip: Voyage) {
        let stalked = |t: &Self, at: V2| t.stalked(h.lord, at);
        let flee = self.lords[h.lord].policy.alarm || stalked(self, h.body.pos) || stalked(self, trip.cast.centre());
        if trip.leg != Leg::Home && flee {
            trip.leg = Leg::Home;
        }
        h.s.wait = None;
        let goal = if trip.leg == Leg::Home { trip.pier } else { trip.cast };
        match trip.leg {
            Leg::Netting => {
                h.s.timer = h.s.timer.saturating_sub(1);
                if h.s.timer == 0 {
                    self.haul_in(world, h, trip.cast);
                    trip.leg = Leg::Home;
                }
            }
            _ if h.body.pos == goal.centre() => match trip.leg {
                Leg::Out => (trip.leg, h.s.timer) = (Leg::Netting, self.takes(h.lord, fishing::NET_SECS)),
                _ => return self.land(map, h),
            },
            _ => match self.chart(map, goal).row(map, h.body.pos, fishing::BOAT_SPEED * WORK_DT) {
                Some(p) => Self::stride(h, p),
                None => return self.land(map, h),
            },
        }
        h.s.errand = Errand::Afloat(trip);
    }

    fn haul_in(&mut self, world: &mut World, h: &mut Hand, cast: Tile) {
        let near = |s: &&School| (s.at.tx - cast.tx).abs().max((s.at.ty - cast.ty).abs()) <= 2;
        let Some(id) = self.schools.iter().filter(near).max_by_key(|s| (s.left, std::cmp::Reverse(s.id))).map(|s| s.id) else { return };
        let Some(mut n) = get_mut::<Node>(world, id) else { return };
        let got = fishing::net(n.left, n.cap);
        n.left -= got;
        if got > 0 {
            self.lords[h.lord].gathered += got as u64;
            self.lords[h.lord].serve(Dish::Fish);
            h.s.load = Some((haul(NodeKind::Fish).0, got));
        }
    }

    /// Out of the boat onto the nearest dry ground, and on with what he has.
    fn land(&mut self, map: &Map, h: &mut Hand) {
        let team = self.lords[h.lord].team;
        let here = Tile::under(h.body.pos);
        let dry = |t: &Tile| self.flow.walkable(team, *t);
        let about = (-3..=3).flat_map(|y| (-3..=3).map(move |x| here.step(x, y))).filter(dry);
        if let Some(t) = about.min_by_key(|t| (dist2(t.centre(), h.body.pos), *t)) {
            h.body.pos = t.centre();
        }
        (h.s.errand, h.s.timer) = (if h.s.work == 0 { Errand::Idle } else { Errand::ToWork }, 0);
        if h.s.load.is_some() {
            self.carry_off(map, h);
        }
    }

    /// Enter somebody at his work, or strike him off it.
    fn count(&mut self, h: &Hand, by: i32) {
        if h.s.calling == Calling::Farming {
            self.lords[h.lord].farmers += by;
        }
        if h.s.work == 0 {
            return;
        }
        let add = |n: &mut u8| *n = (i32::from(*n) + by).max(0) as u8;
        match self.place(h.s.work) {
            Some(p) if h.s.calling == Calling::Building => add(&mut self.places[p].builders),
            Some(p) => add(&mut self.places[p].hands),
            None => add(self.at_node.entry(h.s.work).or_default()),
        }
    }

    /// Note a load on its way. What goes into the stock of a store is nobody's
    /// in particular, even while the store itself is being raised higher.
    fn promise(&mut self, h: &Hand, to: u64, good: Good, n: i32) {
        if let Some(p) = self.place(to)
            && self.for_the_place(h, p)
        {
            self.places[p].coming.add(good, n);
        }
    }

    fn for_the_place(&self, h: &Hand, p: usize) -> bool {
        let p = &self.places[p];
        !(p.b.standing() && p.b.def().store) || (h.s.calling == Calling::Building && h.s.work == p.id)
    }

    pub fn place(&self, id: u64) -> Option<usize> {
        self.places.binary_search_by_key(&id, |p| p.id).ok()
    }

    fn write(&mut self, world: &mut World) {
        let now = world.resource::<Tick>().0;
        for h in &self.hands {
            if h.body != h.was.0 && let Some(mut b) = world.get_mut::<Body>(h.entity) {
                *b = h.body;
            }
            if h.s != h.was.1 && let Some(mut s) = world.get_mut::<Settler>(h.entity) {
                *s = h.s;
            }
        }
        for p in self.places.iter().filter(|p| p.changed) {
            if let Some(raising) = &p.raising && let Some(mut r) = world.get_mut::<Raising>(p.entity) {
                *r = raising.clone();
            }
            if let Some(mut hp) = world.get_mut::<Health>(p.entity) {
                *hp = p.hp;
            }
            if let Some(shop) = p.shop && let Some(mut s) = world.get_mut::<Workshop>(p.entity) {
                *s = shop;
            }
            if let Some(field) = p.field && let Some(mut f) = world.get_mut::<Field>(p.entity) {
                *f = field;
            }
        }
        for l in &self.lords {
            if l.goods != l.before && let Some(mut t) = world.get_mut::<Treasury>(l.entity) {
                t.0 = l.goods;
            }
            if let Some(mut p) = world.get_mut::<Prices>(l.entity).filter(|p| **p != l.prices) {
                *p = l.prices;
            }
            if l.served != [false; DISHES] && let Some(mut t) = world.get_mut::<Table>(l.entity) {
                for (last, _) in t.0.iter_mut().zip(l.served).filter(|(_, came)| *came) {
                    *last = now;
                }
            }
            if l.gathered > 0 && let Some(mut t) = world.get_mut::<Tally>(l.entity) {
                t.gathered += l.gathered;
            }
        }
    }

    pub fn cost(&mut self, map: &Map, team: u8, to: Dest, from: Tile) -> Option<u32> {
        let aim = Aim { team, place: to.id(), service: false };
        self.flow.cost_from(map, aim, |g| to.goals(g), from)
    }

    /// The cheapest way from a store to any side of `to`.
    fn cost_of_side(&mut self, map: &Map, team: u8, store: usize, to: Dest, most: u32) -> Option<u32> {
        let from = self.places[store].dest();
        let door = self.places[store].b.centre();
        let mut sides = Vec::with_capacity(24);
        to.goals(&mut sides);
        // The near side first, so that the far ones need no longer search.
        sides.sort_unstable_by_key(|t| (dist2(t.centre(), door), t.tx, t.ty));
        let aim = Aim { team, place: self.places[store].id, service: false };
        let mut best = None;
        for t in sides {
            let d = self.flow.cost_within(map, aim, |g| from.goals(g), t, best.unwrap_or(most));
            best = d.or(best);
        }
        best
    }

    /// A lord's stores, those with the least to walk between the two places first,
    /// as the crow flies.
    fn stores_about(&self, lord: usize, a: V2, b: V2) -> Vec<usize> {
        let far = |s: usize| {
            let c = self.places[s].b.centre();
            saladin_sim::dist(c, a) + saladin_sim::dist(c, b)
        };
        let mut all: Vec<usize> = self.stores.iter().filter(|s| s.0 == lord).map(|s| s.1).collect();
        all.sort_by_cached_key(|&s| (far(s), s));
        all
    }

    /// The store a man standing here fetches from for a place over there. The
    /// nearest may lie behind a wall; then it is the next one he can walk to.
    fn store_for(&mut self, map: &Map, lord: usize, here: V2, there: V2) -> Result<usize, Wait> {
        let team = self.lords[lord].team;
        let mut why = Wait::NoStore;
        for store in self.stores_about(lord, here, there) {
            if self.places[store].feared {
                why = Wait::Enemy;
            } else if self.cost(map, team, self.places[store].dest(), Tile::under(here)).is_some() {
                return Ok(store);
            } else if why == Wait::NoStore {
                why = Wait::NoWay;
            }
        }
        Err(why)
    }

    /// Decide which works may go on now. Earlier drawings have first call on the
    /// stock: a later one starts only with what they will not need, so a dear
    /// building is never starved by a stream of cheap ones.
    fn queue_works(&mut self, map: &Map) {
        for l in 0..self.lords.len() {
            let mut line: Vec<(u8, u64, usize)> = self
                .places
                .iter()
                .enumerate()
                .filter(|(_, p)| p.lord == l)
                .filter_map(|(n, p)| Some((p.raising.as_ref()?.turn, p.id, n)))
                .collect();
            line.sort_unstable();
            let mut stock = self.lords[l].goods;
            let team = self.lords[l].team;
            for (_, _, n) in line {
                let p = &self.places[n];
                let (at, dest) = (p.b.centre(), p.dest());
                let stores = self.stores_about(l, at, at);
                // Asked of the store's own field, which one look serves for every site.
                let served = |s: &usize| self.cost_of_side(map, team, *s, dest, u32::MAX).is_some();
                if !stores.iter().any(served) {
                    self.places[n].lacks = Some(if stores.is_empty() { Wait::NoStore } else { Wait::NoWay });
                    continue;
                }
                let p = &mut self.places[n];
                let missing = p.missing();
                let begun = p.raising.as_ref().is_some_and(|r| r.paid != Goods::NONE) || p.coming != Goods::NONE;
                // A great plan is begun with its first loads, or it might ask for
                // more at once than the stores can ever hold.
                let most = FIRST_LOADS * CART;
                let short = stock.lacking(&Goods(missing.0.map(|n| n.min(most))));
                p.lacks = short.map(|(g, n)| Wait::Needs(g, n));
                p.open = begun || short.is_none();
                for (have, want) in stock.0.iter_mut().zip(missing.0) {
                    *have = (*have - want).max(0);
                }
                self.lords[l].promised.add_all(&missing);
            }
        }
    }

    /// Whether another builder would find something to do there now.
    fn site_calls(&self, n: usize) -> bool {
        let p = &self.places[n];
        if p.builders >= p.elbow_room() {
            return false;
        }
        if p.damaged() {
            return p.builders < 2 && p.calm && !p.feared && !self.in_danger(p);
        }
        if !p.open || p.feared {
            return false;
        }
        // One pair of hands for every ten seconds of labour lying ready. Whoever
        // works on inside while it is raised is not one of them.
        let ready = p.labour_ready();
        let goods = &self.lords[p.lord].goods;
        let carry = p.missing().0.iter().zip(goods.0).any(|(m, have)| *m > 0 && have > 0);
        ready > Fx::from_num(10 * i32::from(p.builders)) || (carry && p.builders < p.elbow_room())
    }

    fn in_danger(&self, p: &Place) -> bool {
        let (team, at) = (self.lords[p.lord].team, p.b.centre());
        self.foes.iter().any(|f| saladin_sim::hostile(team, f.0) && dist2(f.2, at) < DANGER * DANGER)
    }

    /// Why a workshop would stand still now, if it would.
    fn shop_waits(&self, n: usize) -> Option<Wait> {
        let p = &self.places[n];
        let (shop, lord) = (p.shop?, &self.lords[p.lord]);
        if shop.paused {
            return Some(Wait::Halted);
        }
        if p.feared {
            return Some(Wait::Enemy);
        }
        if p.b.kind == BuildingKind::Market {
            return self.surplus(p.lord).is_none().then_some(Wait::NoSurplus);
        }
        let made = p.recipe().map_or(if p.b.kind == BuildingKind::PitchWorks { Good::Pitch } else { Good::Food }, |r| r.gives.0);
        if made == Good::Flour && !lord.bread {
            return Some(Wait::NeedsWorks(BuildingKind::Bakery));
        }
        if p.dry && shop.output == 0 {
            return Some(Wait::NoDeposit(quarry(p.b.kind)));
        }
        let ends_as = if made == Good::Flour { Good::Food } else { made };
        if lord.full(ends_as) {
            return Some(Wait::Full(ends_as));
        }
        if shop.output > 0 || shop.progress > Fx::ZERO {
            return None;
        }
        let r = p.recipe()?;
        // Somebody new is called in only for more than a single turn.
        let turns = if p.hands == 0 { 2 } else { 1 };
        Good::ALL.iter().find_map(|&g| {
            let need = r.takes.get(g) * turns;
            let have = shop.input.get(g) + p.coming.get(g) + lord.goods.get(g) + self.ready_elsewhere(p.lord, g);
            (need > have).then_some(Wait::Needs(g, need - have))
        })
    }

    /// What lies in greatest plenty beyond what the town will want itself.
    fn surplus(&self, l: usize) -> Option<(i32, Good)> {
        let lord = &self.lords[l];
        let over = |g: Good| lord.goods.get(g) - lord.promised.get(g).max(lord.room * 7 / 10);
        Good::ALL
            .iter()
            .filter(|&&g| !matches!(g, Good::Gold | Good::Grain | Good::Flour))
            .map(|&g| (over(g), g))
            .filter(|s| s.0 >= CART)
            .max_by_key(|s| (s.0, std::cmp::Reverse(s.1)))
    }

    /// Finished goods lying in other workshops.
    fn ready_elsewhere(&self, lord: usize, good: Good) -> i32 {
        self.places
            .iter()
            .filter(|p| p.lord == lord && p.recipe().is_some_and(|r| r.gives.0 == good))
            .filter_map(|p| p.shop.map(|s| s.output))
            .sum()
    }

    fn shop_calls(&self, n: usize) -> i32 {
        let p = &self.places[n];
        if !p.b.standing() || p.shop.is_none() || self.shop_waits(n).is_some() {
            return 0;
        }
        if p.b.kind == BuildingKind::Market {
            let load = self.surplus(p.lord).map_or(0, |s| s.0);
            return (load / CART + 1).min(i32::from(MARKET_HANDS));
        }
        if p.b.kind == BuildingKind::Fishery {
            let at = |h: &&Hand| h.s.work == p.id && matches!(h.s.errand, Errand::Afloat(_) | Errand::Hauling { .. });
            return (self.hands.iter().filter(at).count() as i32 + p.nets).min(i32::from(fishing::BOATS));
        }
        let Some(r) = p.recipe() else { return i32::from(SHOP_HANDS) };
        let goods = &self.lords[p.lord].goods;
        let plenty = Good::ALL.iter().all(|&g| r.takes.get(g) * 4 <= goods.get(g) + p.shop.map_or(0, |s| s.input.get(g)));
        if plenty { i32::from(SHOP_HANDS) } else { 1 }
    }

    /// Share people out among the callings by what the player wants and what
    /// there is to do.
    fn board(&mut self, world: &mut World, map: &Map, l: usize) {
        let mut pinned = [0; CALLINGS];
        let mut count = [0; CALLINGS];
        let mut people = 0;
        for h in self.hands.iter().filter(|h| h.lord == l) {
            if h.s.pinned {
                pinned[h.s.calling as usize] += 1;
            } else if !matches!(h.s.errand, Errand::Enlisting { .. }) {
                people += 1;
                count[h.s.calling as usize] += 1;
            }
        }
        if people == 0 {
            return;
        }
        let mut room = [0; CALLINGS];
        for n in 0..self.places.len() {
            let p = &self.places[n];
            if p.lord != l {
                continue;
            }
            let lord = &self.lords[l];
            if p.b.standing() && p.field.is_some() {
                if p.feared {
                    continue;
                }
                room[Calling::Farming as usize] += lord.headroom(Good::Food, i32::from(p.field_hands()));
            } else if p.shop.is_some() {
                room[calling_at(p.b.kind) as usize] += self.shop_calls(n);
            }
            if self.site_calls(n) || p.builders > 0 && (p.open || p.damaged()) {
                let ready = (p.labour_ready() / 10).ceil().to_num::<i32>() + p.missing().0.iter().sum::<i32>() / CART;
                room[Calling::Building as usize] += ready.clamp(1, i32::from(p.elbow_room()));
            }
        }
        let id = self.lords[l].id;
        self.cut_off.retain(|c| c.0 != id);
        for kind in [NodeKind::Timber, NodeKind::Stone, NodeKind::Iron, NodeKind::Gold, NodeKind::Herd] {
            let good = haul(kind).0;
            let useful = kind != NodeKind::Iron || self.wants_iron(l);
            if useful && !self.lords[l].full(good) {
                let open = self.diggings(world, map, l, kind);
                if open == 0 && self.shut_away(world, l, kind) {
                    self.cut_off.push((id, kind));
                }
                let free = open * i32::from(NODE_HANDS);
                let places = free.min(if kind == NodeKind::Herd { 6 } else { 60 });
                room[calling_for(kind) as usize] += self.lords[l].headroom(good, places);
            }
        }
        for (r, p) in room.iter_mut().zip(pinned) {
            *r = (*r - p).max(0);
        }
        let want = placed(self.lords[l].policy.labour, room, people);
        let short = |count: &[i32; CALLINGS]| {
            (0..CALLINGS).filter(|&c| count[c] < want[c]).max_by_key(|&c| (want[c] - count[c], std::cmp::Reverse(c)))
        };
        // What there is to do wavers from one look to the next. Whoever has taken
        // something up is let be until his trade is clearly overfull or another
        // is thinly manned, and a builder until his site stands, or nobody would
        // ever finish anything.
        let shares = self.lords[l].policy.labour;
        let bound = |h: &Hand, over: i32, thin: bool| {
            let from = h.s.calling as usize;
            let busy = h.s.work != 0 && h.s.wait.is_none() && shares[from] > 0;
            busy && (h.s.calling == Calling::Building || !thin && over <= 1 + want[from] / 8)
        };
        while let Some(to) = short(&count) {
            let calls = self.where_needed(l, Calling::ALL[to]);
            let thin = (want[to] - count[to]) * 4 > count[to];
            let free = |h: &Hand| {
                let from = h.s.calling as usize;
                let over = count[from] - want[from];
                h.lord == l && over > 0 && can_change(&h.s) && h.host == 0 && !bound(h, over, thin)
            };
            let pick = self.hands.iter().enumerate().filter(|(_, h)| free(h)).min_by_key(|(_, h)| {
                (h.s.wait.is_none(), h.s.errand == Errand::Working, calls.map_or(Fx::ZERO, |c| dist2(c, h.body.pos)), h.id)
            });
            let Some((n, _)) = pick else { break };
            let mut h = self.hands[n];
            count[h.s.calling as usize] -= 1;
            count[to] += 1;
            self.count(&h, -1);
            h.s = Settler { calling: Calling::ALL[to], ..Settler::default() };
            self.count(&h, 1);
            self.hands[n] = h;
        }
    }

    fn where_needed(&self, l: usize, calling: Calling) -> Option<V2> {
        (0..self.places.len()).filter(|&n| self.places[n].lord == l).find_map(|n| {
            let p = &self.places[n];
            let calls = match calling {
                Calling::Building => self.site_calls(n),
                Calling::Craft => p.shop.is_some() && i32::from(p.hands) < self.shop_calls(n),
                Calling::Farming => p.field_hands() > 0 && p.hands == 0,
                _ => false,
            };
            calls.then(|| p.b.centre())
        })
    }

    fn wants_iron(&self, l: usize) -> bool {
        self.lords[l].promised.get(Good::Iron) > 0
            || self.places.iter().any(|p| p.lord == l && p.b.kind == BuildingKind::Smithy && p.b.standing())
    }

    /// How well the town is off for something dug, in hundredths of what it
    /// should have in hand.
    fn plenty(&self, l: usize, kind: NodeKind) -> i32 {
        let want = match kind {
            NodeKind::Stone => 120,
            NodeKind::Iron => 40,
            _ => 60,
        };
        let good = haul(kind).0;
        let digging = self.hands.iter().filter(|h| h.lord == l && h.s.load.is_some_and(|(g, _)| g == good)).count() as i32;
        let lord = &self.lords[l];
        (lord.goods.get(good) + digging * 4) * 100 / (want + lord.promised.get(good))
    }

    fn look_round(&mut self, world: &mut World, map: &Map, l: usize, kind: NodeKind) -> usize {
        if let Some(n) = self.near.iter().position(|n| (n.0, n.1) == (l, kind)) {
            return n;
        }
        let stores: Vec<V2> = self.stores.iter().filter(|s| s.0 == l).map(|s| self.places[s.1].b.centre()).collect();
        let mut found: Vec<Deposit> = world
            .query::<(&GameId, &Node)>()
            .iter(world)
            .filter(|(_, n)| n.kind == kind && n.left > 0)
            .filter_map(|(id, n)| {
                // What lies over water is no nearer for being in sight.
                let at = Tile::under(n.at);
                let ashore = |s: &&V2| {
                    (-1..=1).any(|y| (-1..=1).any(|x| map.connected(Domain::Land, **s, at.step(x, y).centre())))
                };
                let d = stores.iter().filter(ashore).map(|s| dist2(*s, n.at)).min()?;
                (d <= GATHER_REACH * GATHER_REACH).then_some((d, id.0, at))
            })
            .collect();
        found.sort_unstable();
        self.near.push((l, kind, found));
        self.near.len() - 1
    }

    /// The way from a deposit to whichever store is soonest reached. The nearest
    /// one to look at may lie behind a wall.
    fn carry(&mut self, map: &Map, team: u8, l: usize, (id, t): (u64, Tile), most: u32) -> Option<u32> {
        const ASKED: usize = 3;
        let mut best = None;
        for store in self.stores_about(l, t.centre(), t.centre()).into_iter().take(ASKED) {
            best = self.cost_of_side(map, team, store, Dest::Spot(id, t), best.unwrap_or(most)).or(best);
        }
        best
    }

    /// How many deposits can be worked now, by those who already do as well.
    fn diggings(&mut self, world: &mut World, map: &Map, l: usize, kind: NodeKind) -> i32 {
        let near = self.look_round(world, map, l, kind);
        let calm = |n: &&Deposit| self.dread[l].at(n.2) >= WARY && get::<Node>(world, n.1).is_some_and(|n| n.left > 0);
        let all: Vec<Deposit> = self.near[near].2.iter().filter(calm).copied().collect();
        let team = self.lords[l].team;
        let (mut open, mut looked) = (0, 0);
        // The nearest may all stand behind a river: then the next are looked at.
        for some in all.chunks(LOOK_AT) {
            for &(_, id, t) in some {
                open += i32::from(self.carry(map, team, l, (id, t), WORTH_GOING).is_some());
            }
            looked += some.len();
            if open > 0 {
                break;
            }
        }
        // Where there are many, those further off are taken on trust.
        if open == 0 { 0 } else { open + (all.len() - looked) as i32 }
    }

    /// Whether there is any that no enemy stands over. Asked where none can be
    /// worked, it is walls, water or cliffs that keep people from it.
    fn shut_away(&mut self, world: &World, l: usize, kind: NodeKind) -> bool {
        let there = |n: &Deposit| self.dread[l].at(n.2) >= WARY && get::<Node>(world, n.1).is_some_and(|n| n.left > 0);
        self.near.iter().any(|n| (n.0, n.1) == (l, kind) && n.2.iter().any(there))
    }

    /// The deposit that gives most for the time.
    fn pick_node(&mut self, world: &mut World, map: &Map, l: usize, kind: NodeKind) -> Option<(u64, Tile)> {
        let near = self.look_round(world, map, l, kind);
        // Somebody may have finished one since the list was made.
        let free = |n: &&Deposit| {
            self.at_node.get(&n.1).is_none_or(|&hands| hands < NODE_HANDS)
                && self.dread[l].at(n.2) >= WARY
                && get::<Node>(world, n.1).is_some_and(|n| n.left > 0)
        };
        let all: Vec<Deposit> = self.near[near].2.iter().filter(free).copied().collect();
        let team = self.lords[l].team;
        // Time for one trip there and back, by what comes home with it.
        let dig = (haul(kind).2 * SETTLER_SPEED * i64::from(TILE)).to_num::<u32>();
        let mut first: Option<(u32, u64, Tile)> = None;
        for some in all.chunks(LOOK_AT) {
            for &(_, id, t) in some {
                let richer = 100 + prospect::vein_pct(map, kind, t) as u32;
                // No further than would still beat the best so far.
                let most = first.map_or(WORTH_GOING, |f| ((f.0 + 1) * richer / 100).saturating_sub(dig) / 2 + 1);
                let Some(d) = self.carry(map, team, l, (id, t), most.min(WORTH_GOING)) else { continue };
                let trip = ((2 * d + dig) * 100 / richer, id, t);
                first = Some(first.map_or(trip, |f| f.min(trip)));
            }
            if first.is_some() {
                break;
            }
        }
        first.map(|(_, id, t)| (id, t))
    }

    fn act(&mut self, world: &mut World, map: &Map, tick: u64, h: &mut Hand) {
        if let Errand::Afloat(trip) = h.s.errand {
            return self.afloat(world, map, h, trip);
        }
        let l = h.lord;
        let near = self.dread[l].at(Tile::under(h.body.pos));
        let afraid = h.host == 0 && near < FLEE;
        if let Errand::Enlisting { at } = h.s.errand
            && !afraid
        {
            return self.go_in(world, map, h, at);
        }
        if self.lords[l].policy.alarm {
            if h.s.errand != Errand::Sheltering {
                self.count(h, -1);
                h.s = Settler { errand: Errand::Sheltering, pinned: h.s.pinned, work: if h.s.pinned { h.s.work } else { 0 }, calling: h.s.calling, load: h.s.load, ..Settler::default() };
                self.count(h, 1);
            }
            return self.take_cover(world, map, h);
        }
        if afraid && h.s.errand != Errand::Sheltering {
            self.count(h, -1);
            let work = if h.s.pinned { h.s.work } else { 0 };
            h.s = Settler { errand: Errand::Sheltering, work, wait: None, ..h.s };
            self.count(h, 1);
        }
        if h.s.errand == Errand::Sheltering {
            let peril = match self.place(h.host) {
                Some(p) => self.places[p].feared,
                None => near < WARY,
            };
            h.s.timer = if peril { HIDE } else { h.s.timer.min(HIDE).saturating_sub(1) };
            if h.s.timer > 0 {
                self.take_cover(world, map, h);
                h.s.wait = Some(Wait::Enemy);
                return;
            }
            self.come_out(world, h);
            h.s.wait = None;
            h.s.errand = if h.s.pinned { Errand::ToWork } else { Errand::Idle };
        }
        if h.host != 0 {
            self.come_out(world, h);
        }
        let team = self.lords[l].team;
        if !self.flow.walkable(team, Tile::under(h.body.pos)) {
            match self.flow.step_out(map, team, h.body.pos, SETTLER_SPEED * WORK_DT) {
                Walk::Step(p) => Self::stride(h, p),
                _ => h.s.wait = Some(Wait::NoWay),
            }
            return;
        }
        match h.s.errand {
            Errand::Idle => {
                if h.s.timer > 0 {
                    h.s.timer -= 1;
                } else {
                    self.look_for_work(world, map, h);
                }
            }
            Errand::ToWork => self.go_to_work(world, map, h),
            Errand::Working => self.at_work(world, map, tick, h),
            Errand::Fetching { from, good } => self.fetch(map, h, from, good),
            Errand::Hauling { to } => self.deliver(world, map, h, to),
            Errand::Sheltering | Errand::Enlisting { .. } | Errand::Afloat(_) => {}
        }
    }

    /// To the Keep, or away from the enemy if he stands between.
    fn take_cover(&mut self, world: &mut World, map: &Map, h: &mut Hand) {
        if h.host != 0 {
            return;
        }
        let l = h.lord;
        let keeps = (0..self.places.len()).filter(|&n| {
            let p = &self.places[n];
            p.lord == l && p.b.kind == BuildingKind::Keep && p.b.standing()
        });
        let keep = keeps.min_by_key(|&n| (dist2(self.places[n].b.centre(), h.body.pos), self.places[n].id));
        let Some(shelter) = keep.or_else(|| self.stores_about(l, h.body.pos, h.body.pos).first().copied()) else {
            h.s.wait = Some(Wait::NoStore);
            return;
        };
        let (id, dest) = (self.places[shelter].id, self.places[shelter].dest());
        let team = self.lords[l].team;
        let here = self.dread[l].at(Tile::under(h.body.pos));
        let stride = SETTLER_SPEED * RUN * WORK_DT;
        let aim = Aim { team, place: id, service: false };
        let next = match self.flow.walk(map, aim, |g| dest.goals(g), h.body.pos, lane(h.id), stride * pace(h.id)) {
            Walk::There => return self.go_in(world, map, h, id),
            Walk::Step(p) => Some(p),
            Walk::Lost => None,
        };
        let mut doors = Vec::with_capacity(24);
        dest.goals(&mut doors);
        let left = self.cost(map, team, dest, Tile::under(h.body.pos)).unwrap_or(u32::MAX) / (TILE / 2);
        let dread = &self.dread[l];
        // A horseman makes two strides to his one. Whoever can be inside first
        // runs for the door even if that is toward them.
        let door = doors.iter().map(|&t| dread.at(t)).max().unwrap_or(0);
        let in_time = left.saturating_mul(2) <= u32::from(door);
        if let Some(p) = next.filter(|&p| in_time || dread.at(Tile::under(p)) >= here.min(WARY)) {
            return Self::stride(h, p);
        }
        match self.flow.shrink_back(map, team, &self.dread[l], h.body.pos, dest_centre(&dest), stride) {
            Some(p) => Self::stride(h, p),
            None => h.s.wait = Some(Wait::Enemy),
        }
    }

    fn rest(h: &mut Hand, why: Wait) {
        (h.s.errand, h.s.wait, h.s.timer) = (Errand::Idle, Some(why), LOOK_AGAIN);
    }

    fn set_work(&mut self, h: &mut Hand, work: u64) {
        self.count(h, -1);
        h.s.work = work;
        self.count(h, 1);
    }

    /// One stride toward `to`. True on arrival; a hopeless way ends in rest.
    fn walk(&mut self, map: &Map, h: &mut Hand, to: Dest) -> bool {
        let team = self.lords[h.lord].team;
        let aim = Aim { team, place: to.id(), service: false };
        match self.flow.walk(map, aim, |g| to.goals(g), h.body.pos, lane(h.id), SETTLER_SPEED * WORK_DT * pace(h.id)) {
            Walk::There => {
                h.s.wait = None;
                true
            }
            Walk::Step(p) => {
                let dread = |p: V2| self.dread[h.lord].at(Tile::under(p));
                if dread(p) < FLEE && dread(p) < dread(h.body.pos) {
                    Self::rest(h, Wait::Enemy);
                } else {
                    Self::stride(h, p);
                }
                false
            }
            Walk::Lost => {
                Self::rest(h, Wait::NoWay);
                false
            }
        }
    }

    fn stride(h: &mut Hand, to: V2) {
        if to != h.body.pos {
            h.body.heading = saladin_sim::formation::heading_of(to.sub(h.body.pos));
            h.body.pos = to;
        }
        h.s.wait = None;
    }

    fn go_in(&mut self, world: &mut World, map: &Map, h: &mut Hand, host: u64) {
        if h.host == host {
            return;
        }
        self.come_out(world, h);
        let Some(p) = self.place(host) else {
            Self::rest(h, Wait::NoWay);
            return;
        };
        let errand = h.s.errand;
        if self.walk(map, h, self.places[p].dest()) {
            if let Some((good, n)) = h.s.load.take() {
                self.bank(h.lord, good, n);
            }
            world.entity_mut(h.entity).insert(Housed { host });
            h.host = host;
        }
        h.s.errand = errand;
    }

    /// Out of whatever he was in, at its door.
    fn come_out(&mut self, world: &mut World, h: &mut Hand) {
        if h.host == 0 {
            return;
        }
        world.entity_mut(h.entity).remove::<Housed>();
        if let Some(p) = self.place(h.host) {
            let (dest, team) = (self.places[p].dest(), self.lords[h.lord].team);
            if let Some(door) = self.door(dest, team, h.body.pos, h.id) {
                h.body.pos = door;
            }
        }
        h.host = 0;
    }

    /// An open tile beside a building: the nearest to `toward`, with a few people
    /// spread over the next best.
    pub fn door(&self, of: Dest, team: u8, toward: V2, id: u64) -> Option<V2> {
        let mut sides = Vec::with_capacity(16);
        of.goals(&mut sides);
        sides.retain(|&t| self.flow.walkable(team, t));
        sides.sort_unstable_by_key(|t| (dist2(t.centre(), toward), *t));
        let n = sides.len().min(3) as u64;
        (n > 0).then(|| sides[(id % n) as usize].centre())
    }

    /// What `amount` becomes once it is over the threshold of a store. Nobody is
    /// ever turned away there: full stores stop people setting out, not coming
    /// home, so no carrier can be left holding a load.
    pub fn bank(&mut self, l: usize, good: Good, amount: i32) {
        let lord = &mut self.lords[l];
        let keep = lord.bread && lord.goods.get(Good::Grain) < GRAIN_FOR_MILL * lord.mills;
        let good = if good == Good::Grain && !keep { Good::Food } else { good };
        lord.goods.add(good, amount);
    }

    /// Where a load should go: a workshop that is short of it when one is handy,
    /// else the nearest store.
    fn sink(&mut self, map: &Map, h: &Hand, good: Good, amount: i32) -> Result<u64, Wait> {
        let l = h.lord;
        let (team, here) = (self.lords[l].team, Tile::under(h.body.pos));
        // No way is shorter than a street straight there, so the nearest is asked
        // first and what cannot beat it is never asked at all.
        let mut all: Vec<(u32, usize)> = Vec::with_capacity(16);
        let mut held = false;
        for (n, p) in self.places.iter().enumerate().filter(|(_, p)| p.lord == l && p.b.standing()) {
            let store = p.b.def().store;
            held |= store && p.feared;
            if p.feared {
                continue;
            }
            let made_here = p.recipe().is_some_and(|r| r.gives.0 == good);
            let shop = !store && !made_here && p.wants(good) >= amount.min(8) && (good != Good::Grain || self.lords[l].bread);
            if store || shop {
                let crow = (saladin_sim::dist(p.b.centre(), h.body.pos) - fx!("4")).max(Fx::ZERO) * i64::from(PAVED);
                all.push((crow.to_num::<u32>().saturating_sub(if shop { STRAIGHT_TO_SHOP } else { 0 }), n));
            }
        }
        all.sort_unstable();
        let any = !all.is_empty();
        // One much further off as the crow flies counts only if no nearer one
        // can be reached.
        let store = all.iter().find(|a| self.places[a.1].b.def().store).map_or(u32::MAX, |a| a.0);
        let handy = all.partition_point(|a| a.0 <= store.saturating_add(store / 4 + 8 * TILE));
        // Whatever way is known already keeps the search for the others short.
        let mut best: Option<(u32, u64)> = all[..handy]
            .iter()
            .filter_map(|&(_, n)| {
                let p = &self.places[n];
                let d = self.flow.known(Aim { team, place: p.id, service: false }, here)?;
                Some((if p.b.def().store { d } else { d.saturating_sub(STRAIGHT_TO_SHOP) }, p.id))
            })
            .min();
        for (at, (least, n)) in all.into_iter().enumerate() {
            if best.is_some_and(|b| least > b.0 || at >= handy) {
                break;
            }
            let (id, dest, store) = (self.places[n].id, self.places[n].dest(), self.places[n].b.def().store);
            let gain = if store { 0 } else { STRAIGHT_TO_SHOP };
            let aim = Aim { team, place: id, service: false };
            let most = best.map_or(u32::MAX, |b| b.0 + gain);
            let Some(d) = self.flow.cost_within(map, aim, |g| dest.goals(g), here, most) else { continue };
            let rank = if store { d } else { d.saturating_sub(STRAIGHT_TO_SHOP) };
            if best.is_none_or(|b| (rank, id) < b) {
                best = Some((rank, id));
            }
        }
        best.map(|b| b.1).ok_or(if held { Wait::Enemy } else if any { Wait::NoWay } else { Wait::NoStore })
    }

    fn carry_off(&mut self, map: &Map, h: &mut Hand) {
        let Some((good, n)) = h.s.load else { return };
        // A builder with something left over looks first for a site that wants it.
        if h.s.calling == Calling::Building
            && let Ok(site) = self.site_for(map, h, Some(good))
        {
            self.set_work(h, self.places[site].id);
            self.send(h, site, good, n);
            return;
        }
        match self.sink(map, h, good, n) {
            Ok(to) => {
                let p = self.place(to).expect("just found");
                self.send(h, p, good, n);
            }
            Err(why) => Self::rest(h, why),
        }
    }

    fn send(&mut self, h: &mut Hand, p: usize, good: Good, n: i32) {
        let to = self.places[p].id;
        self.promise(h, to, good, n);
        (h.s.errand, h.s.wait) = (Errand::Hauling { to }, None);
    }

    fn look_for_work(&mut self, world: &mut World, map: &Map, h: &mut Hand) {
        if h.s.load.is_some() {
            return self.carry_off(map, h);
        }
        if h.s.pinned && h.s.work != 0 {
            h.s.errand = Errand::ToWork;
            return self.go_to_work(world, map, h);
        }
        self.set_work(h, 0);
        let l = h.lord;
        let found = match h.s.calling {
            Calling::Farming => self.find_field(world, map, h),
            Calling::Wood => self.find_node(world, map, l, NodeKind::Timber),
            Calling::Rock => self.find_rock(world, map, l),
            Calling::Craft => self.find_shop(h),
            Calling::Building => self.site_for(map, h, None).map(|n| self.places[n].id),
        };
        match found {
            Ok(work) => {
                self.set_work(h, work);
                (h.s.errand, h.s.wait) = (Errand::ToWork, None);
                // Material first, so nobody walks to a bare plot and back.
                if let Some(p) = self.place(work)
                    && self.places[p].raising.is_some()
                {
                    self.start_site(map, h, p);
                }
            }
            Err(why) => Self::rest(h, why),
        }
    }

    fn find_node(&mut self, world: &mut World, map: &Map, l: usize, kind: NodeKind) -> Result<u64, Wait> {
        let good = haul(kind).0;
        if self.lords[l].full(good) {
            return Err(Wait::Full(good));
        }
        if let Some(n) = self.pick_node(world, map, l, kind) {
            return Ok(n.0);
        }
        let near = self.look_round(world, map, l, kind);
        let held = self.near[near].2.iter().any(|n| self.dread[l].at(n.2) < WARY);
        Err(match held {
            true => Wait::Enemy,
            false if self.diggings(world, map, l, kind) > 0 => Wait::NoPlace,
            false if self.shut_away(world, l, kind) => Wait::CutOff(kind),
            false => Wait::NoDeposit(kind),
        })
    }

    fn find_rock(&mut self, world: &mut World, map: &Map, l: usize) -> Result<u64, Wait> {
        let mut kinds = [NodeKind::Stone, NodeKind::Iron, NodeKind::Gold].map(|k| (self.plenty(l, k), k));
        kinds.sort_unstable();
        let mut why = Wait::NoDeposit(NodeKind::Stone);
        for (_, kind) in kinds {
            if kind == NodeKind::Iron && !self.wants_iron(l) {
                continue;
            }
            match self.find_node(world, map, l, kind) {
                Ok(id) => return Ok(id),
                // What can be put right is told before what is not there.
                Err(e) if matches!(why, Wait::NoDeposit(_)) || !matches!(e, Wait::NoDeposit(_)) => why = e,
                Err(_) => {}
            }
        }
        Err(why)
    }

    /// Farmers a field may have, so that every field is tended before any is crowded.
    fn field_share(&self, l: usize) -> u8 {
        let lord = &self.lords[l];
        ((lord.farmers + lord.farms - 1) / lord.farms.max(1)).clamp(1, i32::from(WHEAT.tenders)) as u8
    }

    /// The field or boat that most wants a hand, and whether it is crowded.
    fn ploughland(&self, l: usize, from: V2) -> Option<(bool, u64)> {
        let share = self.field_share(l);
        let field = self
            .places
            .iter()
            .filter(|p| p.lord == l && p.b.standing() && !p.feared && p.hands < p.field_hands())
            .filter_map(|p| {
                let ripe = p.field?.ripe;
                let crowded = p.hands >= share + u8::from(ripe);
                Some((crowded, p.hands, !ripe, dist2(p.b.centre(), from), p.id))
            })
            .min();
        let boat = || {
            let n = (0..self.places.len()).find(|&n| {
                let p = &self.places[n];
                p.lord == l && p.b.kind == BuildingKind::Fishery && i32::from(p.hands) < self.shop_calls(n)
            })?;
            Some((false, self.places[n].id))
        };
        field.map(|f| (f.0, f.4)).or_else(boat)
    }

    fn find_field(&mut self, world: &mut World, map: &Map, h: &Hand) -> Result<u64, Wait> {
        let l = h.lord;
        if self.lords[l].full(Good::Food) {
            return Err(Wait::Full(Good::Food));
        }
        if let Some((_, id)) = self.ploughland(l, h.body.pos) {
            return Ok(id);
        }
        self.find_node(world, map, l, NodeKind::Herd)
            .map_err(|why| match why {
                Wait::Enemy => why,
                _ if self.places.iter().any(|p| p.lord == l && p.field.is_some() && p.feared) => Wait::Enemy,
                _ if self.lords[l].farms > 0 => Wait::NoPlace,
                _ => Wait::NeedsWorks(BuildingKind::Farm),
            })
    }

    fn find_shop(&self, h: &Hand) -> Result<u64, Wait> {
        let mut why = Wait::NoPlace;
        let mut best = None;
        for n in 0..self.places.len() {
            let p = &self.places[n];
            if p.lord != h.lord || p.shop.is_none() || calling_at(p.b.kind) != Calling::Craft {
                continue;
            }
            if let Some(w) = self.shop_waits(n) {
                why = w;
            } else if i32::from(p.hands) < self.shop_calls(n) {
                let rank = (p.hands, dist2(p.b.centre(), h.body.pos), p.id);
                best = Some(best.map_or(rank, |b: (u8, Fx, u64)| b.min(rank)));
            }
        }
        best.map(|b| b.2).ok_or(why)
    }

    fn why_no_site(&self, l: usize) -> Wait {
        let mine = || self.places.iter().filter(|p| p.lord == l);
        if mine().any(|p| p.feared && (p.open || p.damaged())) {
            return Wait::Enemy;
        }
        mine().find_map(|p| p.lacks).unwrap_or(Wait::NoPlace)
    }

    /// The next site for a builder: in drawing order, and along one drawn line
    /// from where he stands. One he cannot walk to is left for somebody who can.
    fn site_for(&mut self, map: &Map, h: &Hand, with: Option<Good>) -> Result<usize, Wait> {
        let mut calling: Vec<usize> = (0..self.places.len())
            .filter(|&n| {
                let p = &self.places[n];
                p.lord == h.lord
                    && match with {
                        Some(g) => p.open && !p.feared && p.builders < p.elbow_room() && p.missing().get(g) > 0,
                        None => self.site_calls(n),
                    }
            })
            .collect();
        if calling.is_empty() {
            return Err(self.why_no_site(h.lord));
        }
        calling.sort_by_cached_key(|&n| {
            let p = &self.places[n];
            let (turn, batch) = p.raising.as_ref().map_or((1, 0), |r| (r.turn, r.batch));
            (turn, batch, dist2(p.b.centre(), h.body.pos), p.id)
        });
        let (team, here) = (self.lords[h.lord].team, Tile::under(h.body.pos));
        calling.into_iter().find(|&n| self.cost(map, team, self.places[n].dest(), here).is_some()).ok_or(Wait::NoWay)
    }

    /// Send a builder for material if the site can use some, or straight to the
    /// site if there is labour lying ready.
    fn start_site(&mut self, map: &Map, h: &mut Hand, p: usize) -> bool {
        let place = &self.places[p];
        let missing = place.missing();
        let goods = self.lords[h.lord].goods;
        let good = Good::ALL.iter().copied().filter(|&g| missing.get(g) > 0 && goods.get(g) > 0).max_by_key(|&g| (missing.get(g), std::cmp::Reverse(g)));
        let others = i32::from(place.builders) - 1;
        let Some(good) = good.filter(|_| place.open && place.labour_ready() <= Fx::from_num(6 * others.max(0) + 3)) else {
            return false;
        };
        let to = place.b.centre();
        let Ok(store) = self.store_for(map, h.lord, h.body.pos, to) else { return false };
        self.places[p].coming.add(good, CART);
        (h.s.errand, h.s.wait) = (Errand::Fetching { from: self.places[store].id, good }, None);
        true
    }

    fn go_to_work(&mut self, world: &mut World, map: &Map, h: &mut Hand) {
        if h.s.load.is_some() {
            return self.carry_off(map, h);
        }
        let work = h.s.work;
        if let Some(p) = self.place(work) {
            let place = &self.places[p];
            let dest = place.dest();
            // Its own people work on while the builders are about.
            let trade = place.b.standing() && (place.shop.is_some() || place.field.is_some());
            let at_home = trade && h.s.calling == calling_at(place.b.kind);
            let site = !at_home && (place.raising.is_some() || place.damaged());
            let calling = if site { Calling::Building } else { calling_at(place.b.kind) };
            if !site && !trade {
                return self.dismiss(h);
            }
            if h.s.calling != calling {
                if !h.s.pinned {
                    return self.dismiss(h);
                }
                self.count(h, -1);
                h.s.calling = calling;
                self.count(h, 1);
            }
            if self.walk(map, h, dest) {
                h.s.errand = Errand::Working;
                h.s.timer = 0;
            }
        } else if let Some(n) = get::<Node>(world, work).filter(|n| n.left > 0).copied() {
            if h.s.pinned && h.s.calling != calling_for(n.kind) {
                self.count(h, -1);
                h.s.calling = calling_for(n.kind);
                self.count(h, 1);
            }
            if n.kind == NodeKind::Fish {
                return self.dismiss(h);
            }
            if self.walk(map, h, Dest::Spot(work, Tile::under(n.at))) {
                h.s.errand = Errand::Working;
                h.s.timer = self.takes(h.lord, haul(n.kind).2);
            }
        } else {
            self.dismiss(h);
        }
    }

    /// His work is gone or never was any; the board has him back.
    fn dismiss(&mut self, h: &mut Hand) {
        self.set_work(h, 0);
        (h.s.errand, h.s.pinned, h.s.timer) = (Errand::Idle, false, 0);
    }

    fn takes(&self, l: usize, secs: Fx) -> u16 {
        let secs = secs * 100 / i64::from(100 + self.lords[l].pace);
        (secs * i64::from(PER_SEC)).round().to_num::<u16>().max(1)
    }

    fn at_work(&mut self, world: &mut World, map: &Map, tick: u64, h: &mut Hand) {
        let Some(p) = self.place(h.s.work) else { return self.at_node(world, map, tick, h) };
        let place = &self.places[p];
        if place.raising.is_some() && h.s.calling == Calling::Building {
            self.at_site(map, h, p);
        } else if place.damaged() && h.s.calling == Calling::Building {
            self.mend(map, h, p);
        } else if place.field.is_some() && h.s.calling == Calling::Farming {
            self.at_field(map, tick, h, p);
        } else if place.shop.is_some() && h.s.calling == calling_at(place.b.kind) {
            self.at_shop(world, map, h, p);
        } else {
            self.dismiss(h);
        }
    }

    fn at_node(&mut self, world: &mut World, map: &Map, tick: u64, h: &mut Hand) {
        let id = h.s.work;
        let Some(n) = get::<Node>(world, id).copied().filter(|n| n.left > 0) else {
            return self.dismiss(h);
        };
        h.body.heading = saladin_sim::formation::heading_of(n.at.sub(h.body.pos));
        if h.s.timer > 1 {
            h.s.timer -= 1;
            return;
        }
        let (good, load, _) = haul(n.kind);
        let got = load.min(n.left);
        if n.left == got && n.regen == 0 {
            despawn(world, id);
        } else if let Some(mut n) = get_mut::<Node>(world, id) {
            n.left -= got;
        }
        // Rich rock gives more for the same digging. Odd parts even out.
        let rich = got * (100 + prospect::vein_pct(map, n.kind, Tile::under(n.at)));
        let got = (rich + (hash2_u32(h.id as i32, tick as i32, 3) % 100) as i32) / 100;
        self.lords[h.lord].gathered += got as u64;
        if n.kind == NodeKind::Herd {
            self.lords[h.lord].serve(Dish::Game);
        }
        h.s.load = Some((good, got));
        self.carry_off(map, h);
    }

    fn at_field(&mut self, map: &Map, tick: u64, h: &mut Hand, p: usize) {
        let l = h.lord;
        let (crop, field) = self.places[p].crop().expect("something grows here");
        if self.lords[l].full(Good::Food) && !h.s.pinned {
            self.set_work(h, 0);
            return Self::rest(h, Wait::Full(Good::Food));
        }
        // Up and down the furrows, slowly.
        let tiles = self.places[p].b.tiles().count() as u32;
        let turn = tick / (u64::from(TEND_SECS) * TICKS_PER_SECOND / 2);
        let spot = hash2_u32(h.id as i32, turn as i32, 7) % tiles;
        let spot = self.places[p].b.tiles().nth(spot as usize).expect("within the field").centre().add(lane(h.id));
        if map.segment_clear(Domain::Land, h.body.pos, spot) {
            Self::stride(h, saladin_sim::step_toward(h.body.pos, spot, fx!("0.12"), fx!("0.01")).pos);
        }
        if h.s.timer > 0 {
            h.s.timer -= 1;
            if h.s.timer > 0 {
                return;
            }
            if field.ripe && field.crop > 0 {
                let got = crop.sheaf(field.cap).min(field.crop);
                let place = &mut self.places[p];
                place.changed = true;
                let f = place.field.as_mut().expect("read above");
                f.crop -= got;
                if f.crop == 0 {
                    (f.ripe, f.standing, f.young) = (false, 0, false);
                }
                self.lords[l].gathered += got as u64;
                if crop.gives == Good::Food {
                    self.lords[l].serve(Dish::Fruit);
                }
                h.s.load = Some((crop.gives, got));
                return self.carry_off(map, h);
            }
        }
        let enough = (self.field_share(l) + u8::from(field.ripe)).min(crop.hands(field.ripe));
        if self.places[p].hands > enough && !h.s.pinned {
            return self.dismiss(h);
        }
        h.s.timer = if field.ripe { self.takes(l, REAP_SECS) } else { TEND_SECS * PER_SEC / 4 };
    }

    /// Those who work on one building spread out over as much of the way round it
    /// as is open: each has a place of his own there, and walks to it.
    fn take_post(&self, map: &Map, h: &mut Hand, b: &Building) {
        let round = placement::Round::of(b.kind, b.at, b.facing);
        let team = self.lords[h.lord].team;
        let open = |from: i32, to: i32| {
            let t = round.tile(to);
            self.flow.walkable(team, t) && map.segment_clear(Domain::Land, round.tile(from).centre(), t.centre())
        };
        let next = round.find(Tile::under(h.body.pos)).map(|now| {
            let back = (1..round.steps()).take_while(|n| open(now - n + 1, now - n)).count() as i32;
            let on = (1..round.steps() - back).take_while(|n| open(now + n - 1, now + n)).count() as i32;
            let whole = back + on + 1 == round.steps();
            let first = if whole { 0 } else { now - back };
            let own = first + (hash2_u32(h.id as i32, b.at.tx * 1024 + b.at.ty, 11) % (back + on + 1) as u32) as i32;
            let mut ahead = own - now;
            if whole && ahead.abs() * 2 > round.steps() {
                ahead -= ahead.signum() * round.steps();
            }
            now + ahead.signum()
        });
        let reach = SETTLER_SPEED * WORK_DT * pace(h.id);
        let to = next.map(|n| round.tile(n).centre().add(lane(h.id)));
        if let Some(to) = to.filter(|&to| to != h.body.pos && map.segment_clear(Domain::Land, h.body.pos, to)) {
            Self::stride(h, saladin_sim::step_toward(h.body.pos, to, reach, fx!("0.01")).pos);
        } else {
            h.body.heading = saladin_sim::formation::heading_of(b.centre().sub(h.body.pos));
        }
    }

    fn at_site(&mut self, map: &Map, h: &mut Hand, p: usize) {
        if h.s.timer > 0 {
            h.s.timer -= 1;
        } else {
            h.s.timer = PER_SEC;
            if self.start_site(map, h, p) {
                return;
            }
        }
        let place = &mut self.places[p];
        if place.labour_ready() > Fx::ZERO {
            place.crew += 1;
            h.s.wait = None;
            let b = place.b;
            self.take_post(map, h, &b);
            return;
        }
        if self.start_site(map, h, p) {
            return;
        }
        let place = &self.places[p];
        if place.coming != Goods::NONE || h.s.pinned {
            let why = place.missing().0.iter().zip(Good::ALL).find(|(n, _)| **n > 0).map(|(n, g)| Wait::Needs(*g, *n));
            let coming = place.coming.0.iter().zip(Good::ALL).find(|(n, _)| **n > 0).map(|(n, g)| Wait::Needs(*g, *n));
            h.s.wait = why.or(coming);
            // Somebody else is bringing it; another site may use him meanwhile.
            if h.s.pinned || self.site_for(map, h, None).is_err() {
                return;
            }
        }
        self.dismiss(h);
    }

    /// A tenth of the hurt at a time, for half the price of what is mended.
    fn mend(&mut self, map: &Map, h: &mut Hand, p: usize) {
        if !self.places[p].calm || self.in_danger(&self.places[p]) {
            h.s.wait = Some(Wait::Enemy);
            if !h.s.pinned {
                self.set_work(h, 0);
                Self::rest(h, Wait::Enemy);
            }
            return;
        }
        if h.s.timer > 0 {
            h.s.timer -= 1;
            h.s.wait = None;
            let b = self.places[p].b;
            self.take_post(map, h, &b);
            return;
        }
        let place = &self.places[p];
        let max = place.hp.max.max(1);
        let after = (place.hp.hp + (max / 20).max(1)).min(max);
        let price = saladin_sim::structures::price_at(place.b.kind, place.b.level);
        let mut cost = price.share(after, max * 2);
        for (c, had) in cost.0.iter_mut().zip(price.share(place.hp.hp, max * 2).0) {
            *c -= had;
        }
        if let Some((good, n)) = self.lords[h.lord].goods.lacking(&cost) {
            return Self::rest(h, Wait::Needs(good, n));
        }
        self.lords[h.lord].goods.pay(&cost);
        self.places[p].hp.hp = after;
        self.places[p].changed = true;
        h.s.timer = self.takes(h.lord, fx!("2"));
    }

    fn at_shop(&mut self, world: &mut World, map: &Map, h: &mut Hand, p: usize) {
        if self.places[p].b.kind == BuildingKind::Market {
            return self.at_market(map, h, p);
        }
        if self.places[p].b.kind == BuildingKind::Fishery {
            return self.put_out(map, h, p);
        }
        let place = &mut self.places[p];
        let pace = 100 + self.lords[h.lord].pace + place.lie;
        let shop = place.shop.as_mut().expect("a workshop has one");
        h.body.heading = saladin_sim::formation::heading_of(place.b.centre().sub(h.body.pos));
        // A turn begun is a turn finished.
        if shop.progress > Fx::ZERO && h.s.timer == 1 && !shop.paused {
            place.changed = true;
            h.s.wait = None;
            shop.progress += WORK_DT * i64::from(pace) / 100;
            let (secs, made) = match &place.b.def().recipe {
                Some(r) => (r.secs, r.gives.1),
                None => (haul(NodeKind::Pitch).2, 0),
            };
            if shop.progress < secs {
                return;
            }
            shop.progress = Fx::ZERO;
            h.s.timer = 0;
            let made = if made > 0 { made } else { self.draw_pitch(world, h.lord, p) };
            if self.places[p].b.kind == BuildingKind::Bakery {
                self.lords[h.lord].serve(Dish::Bread);
            }
            self.places[p].shop.as_mut().expect("read above").output += made;
        }
        if h.s.timer == 1 {
            h.s.timer = 0;
        }
        // Two draw pitch side by side; two millers cannot share a stone.
        self.places[p].busy = self.places[p].recipe().is_some() && self.hands.iter().any(|o| o.id != h.id && o.s.work == h.s.work && o.s.errand == Errand::Working && o.s.timer == 1);
        self.next_at_shop(map, h, p);
    }

    /// Porters bring what the stores can spare to the merchants' tables.
    fn at_market(&mut self, map: &Map, h: &mut Hand, p: usize) {
        let l = h.lord;
        let place = &self.places[p];
        h.body.heading = saladin_sim::formation::heading_of(place.b.centre().sub(h.body.pos));
        let why = match self.shop_waits(p) {
            Some(why) => why,
            None => {
                let good = self.surplus(l).expect("or it would wait").1;
                let at = place.b.centre();
                match self.store_for(map, l, h.body.pos, at) {
                    Ok(store) => {
                        self.places[p].coming.add(good, CART);
                        (h.s.errand, h.s.wait, h.s.timer) = (Errand::Fetching { from: self.places[store].id, good }, None, 0);
                        return;
                    }
                    Err(why) => why,
                }
            }
        };
        if h.s.pinned {
            h.s.wait = Some(why);
        } else {
            self.set_work(h, 0);
            Self::rest(h, why);
        }
    }

    /// What a craftsman turns to between two pieces of work: clear the finished
    /// goods, keep the hopper full, and work.
    fn next_at_shop(&mut self, map: &Map, h: &mut Hand, p: usize) {
        let waits = self.shop_waits(p);
        let place = &self.places[p];
        let shop = place.shop.expect("a workshop has one");
        if shop.progress > Fx::ZERO && !place.busy && !shop.paused {
            (h.s.timer, h.s.wait) = (1, None);
            return;
        }
        let recipe = place.recipe();
        let ready = !shop.paused && waits.is_none() && !place.busy && shop.output < SHOP_STACK
            && recipe.is_none_or(|r| shop.input.covers(&r.takes));
        let made = recipe.map_or_else(|| haul(quarry(place.b.kind)).0, |r| r.gives.0);
        let load = CART.min(recipe.map_or(12, |r| r.gives.1 * 2));
        if shop.output >= load || (shop.output > 0 && !ready) {
            let n = shop.output.min(CART);
            let place = &mut self.places[p];
            place.changed = true;
            place.shop.as_mut().expect("read above").output -= n;
            h.s.load = Some((made, n));
            h.s.timer = 0;
            return self.carry_off(map, h);
        }
        // With a mate at the stone, or nothing to put in it, fetch.
        if !ready && waits.is_none() && self.fetch_for(map, h, p) {
            return;
        }
        if ready {
            let place = &mut self.places[p];
            place.changed = true;
            let shop = place.shop.as_mut().expect("read above");
            if let Some(r) = recipe {
                shop.input.pay(&r.takes);
            }
            shop.progress = WORK_DT;
            (h.s.timer, h.s.wait) = (1, None);
            return;
        }
        let short = recipe.and_then(|r| shop.input.lacking(&r.takes)).map(|(g, n)| Wait::Needs(g, n));
        let why = waits.or(short).unwrap_or(Wait::NoPlace);
        if h.s.pinned {
            h.s.wait = Some(why);
        } else {
            self.set_work(h, 0);
            Self::rest(h, why);
        }
    }

    /// Set out for the ingredient this workshop is shortest of.
    fn fetch_for(&mut self, map: &Map, h: &mut Hand, p: usize) -> bool {
        let Some(r) = self.places[p].recipe() else { return false };
        let l = h.lord;
        let place = &self.places[p];
        let shop = place.shop.expect("a workshop has one");
        let mut goods: Vec<(i32, Good)> = Good::ALL
            .iter()
            .filter(|&&g| r.takes.get(g) > 0 && place.wants(g) > 0)
            .map(|&g| ((shop.input.get(g) + place.coming.get(g)) * 100 / r.takes.get(g), g))
            .collect();
        goods.sort_unstable();
        let (at, team) = (place.b.centre(), self.lords[l].team);
        for (_, good) in goods {
            let mut from: Vec<(Fx, usize)> = Vec::new();
            for n in 0..self.places.len() {
                let q = &self.places[n];
                if q.lord != l || !q.b.standing() || q.feared {
                    continue;
                }
                let stocked = q.b.def().store && self.lords[l].goods.get(good) >= r.takes.get(good);
                let made = q.recipe().is_some_and(|m| m.gives.0 == good) && q.shop.is_some_and(|s| s.output >= r.takes.get(good));
                if stocked || made {
                    from.push((dist2(q.b.centre(), at), n));
                }
            }
            from.sort_unstable();
            for (_, n) in from {
                if self.cost(map, team, self.places[n].dest(), Tile::under(h.body.pos)).is_some() {
                    self.places[p].coming.add(good, CART);
                    (h.s.errand, h.s.wait, h.s.timer) = (Errand::Fetching { from: self.places[n].id, good }, None, 0);
                    return true;
                }
            }
        }
        false
    }

    fn fetch(&mut self, map: &Map, h: &mut Hand, from: u64, good: Good) {
        let (Some(store), Some(site)) = (self.place(from), self.place(h.s.work)) else {
            return self.dismiss(h);
        };
        if !self.walk(map, h, self.places[store].dest()) {
            return;
        }
        let l = h.lord;
        let place = &self.places[site];
        // His own promise is counted in `coming`; he takes what is really wanted.
        let want = match &place.raising {
            // Along a line he takes a full load and feeds piece after piece.
            Some(_) if place.b.def().pen == Pen::Line => CART,
            Some(r) => place.job().0.get(good) - r.paid.get(good) - (place.coming.get(good) - CART),
            None if place.b.kind == BuildingKind::Market => CART,
            None => place.wants(good) + CART,
        };
        let here = &mut self.places[store];
        let have = match &here.shop {
            Some(s) => s.output,
            None => self.lords[l].goods.get(good),
        };
        let n = want.min(CART).min(have);
        self.places[site].coming.add(good, -CART);
        if n <= 0 {
            (h.s.errand, h.s.timer) = (Errand::ToWork, 0);
            return;
        }
        let here = &mut self.places[store];
        if let Some(s) = &mut here.shop {
            s.output -= n;
            here.changed = true;
        } else {
            self.lords[l].goods.add(good, -n);
        }
        h.s.load = Some((good, n));
        self.send(h, site, good, n);
    }

    fn deliver(&mut self, world: &World, map: &Map, h: &mut Hand, to: u64) {
        let Some((good, n)) = h.s.load else { return self.dismiss(h) };
        let Some(p) = self.place(to) else {
            return self.carry_off(map, h);
        };
        if !self.walk(map, h, self.places[p].dest()) {
            return;
        }
        let mut left = n;
        let place = &mut self.places[p];
        let wanted = place.job().0.get(good);
        if let Some(r) = place.raising.as_mut().filter(|_| !place.b.standing() || h.s.work == place.id && h.s.calling == Calling::Building) {
            let used = n.min((wanted - r.paid.get(good)).max(0));
            r.paid.add(good, used);
            place.changed |= used > 0;
            left -= used;
        } else if place.b.standing() && place.recipe().is_some_and(|r| r.takes.get(good) > 0) {
            place.changed = true;
            place.shop.as_mut().expect("a workshop has one").input.add(good, n);
            left = 0;
        } else if place.b.standing() && place.b.kind == BuildingKind::Market {
            let lord = &mut self.lords[h.lord];
            let (gold, prices) = lord.prices.0.sell(good, n);
            lord.goods.add(Good::Gold, gold);
            lord.prices.0 = prices;
            left = 0;
        }
        if self.for_the_place(h, p) {
            self.places[p].coming.add(good, -n);
        }
        let place = &self.places[p];
        if left > 0 && place.b.standing() && place.b.def().store {
            self.bank(h.lord, good, left);
            left = 0;
        }
        h.s.load = (left > 0).then_some((good, left));
        h.s.timer = 0;
        if left > 0 {
            return self.carry_off(map, h);
        }
        self.after_delivery(world, h);
    }

    /// Back to the same work, unless the town has enough of it.
    fn after_delivery(&mut self, world: &World, h: &mut Hand) {
        let work = h.s.work;
        if work == 0 {
            h.s.errand = Errand::Idle;
            return;
        }
        // A digger looks round after every load, for the town's need shifts.
        if let Some(mine) = get::<Node>(world, work).map(|n| n.kind).filter(|_| !h.s.pinned) {
            let best = [NodeKind::Stone, NodeKind::Iron, NodeKind::Gold]
                .into_iter()
                .filter(|&k| k != NodeKind::Iron || self.wants_iron(h.lord))
                .map(|k| self.plenty(h.lord, k))
                .min();
            let shift = h.s.calling == Calling::Rock && best.is_some_and(|b| self.plenty(h.lord, mine) > b * 2 + 50);
            // The herd is only for those who have nothing to plough or to sail.
            let settled = mine == NodeKind::Herd && self.ploughland(h.lord, h.body.pos).is_some_and(|p| !p.0);
            if shift || settled || self.lords[h.lord].full(haul(mine).0) {
                return self.dismiss(h);
            }
        }
        h.s.errand = Errand::ToWork;
    }

    /// The fullest seep a pitch works can reach.
    fn fullest_seep(world: &mut World, b: &Building) -> Option<u64> {
        let (at, reach) = (b.centre(), placement::DEPOSIT_REACH);
        let mut all = world.query::<(&GameId, &Node)>();
        all.iter(world)
            .filter(|(_, n)| n.kind == NodeKind::Pitch && n.left > 0 && dist2(n.at, at) <= reach * reach)
            .map(|(id, n)| (std::cmp::Reverse(n.left), id.0))
            .min()
            .map(|n| n.1)
    }

    /// What the seep gives in one turn.
    fn draw_pitch(&mut self, world: &mut World, l: usize, p: usize) -> i32 {
        let b = self.places[p].b;
        let Some(id) = Self::fullest_seep(world, &b) else { return 0 };
        let mut n = get_mut::<Node>(world, id).expect("just listed");
        let got = haul(NodeKind::Pitch).1.min(n.left);
        n.left -= got;
        self.lords[l].gathered += got as u64;
        got
    }
}

/// Half the width of a person to one side or the other, always the same for him.
fn lane(id: u64) -> V2 {
    let h = hash2_u32(id as i32, 0, 0x1a9e);
    let part = |v: u32| (Fx::from_num(v % 5) - Fx::from_num(2)) / 8;
    V2::new(part(h), part(h >> 8))
}

/// How fast he walks beside others, so that those who set out together do not
/// stay in step.
fn pace(id: u64) -> Fx {
    Fx::ONE + (Fx::from_num(hash2_u32(id as i32, 1, 0x1a9e) % 9) - Fx::from_num(4)) / 40
}

/// The deposit a workshop without a recipe lives on.
fn quarry(kind: BuildingKind) -> NodeKind {
    if kind == BuildingKind::PitchWorks { NodeKind::Pitch } else { NodeKind::Fish }
}

/// Whether taking him off his work now would waste nothing.
fn dest_centre(d: &Dest) -> V2 {
    match *d {
        Dest::Piece(_, b) => b.centre(),
        Dest::Spot(_, t) => t.centre(),
    }
}

fn can_change(s: &Settler) -> bool {
    !s.pinned
        && s.load.is_none()
        && matches!(s.errand, Errand::Idle | Errand::ToWork | Errand::Working)
        && (s.wait.is_some() || s.errand != Errand::Working || s.calling != Calling::Craft)
}

/// What a tile costs to cross for a carrier, or for the reach of a service.
pub(crate) fn toll(map: &Map, works: &Works, team: u8, t: Tile, service: bool) -> Option<u32> {
    saladin_sim::flow::toll(map, t, works.cell(t).map_or(Piece::Open, piece_of), team, service)
}

/// The town as its last turn left it, and its lord in it.
pub(super) fn town_of(world: &World, player: u64) -> Option<(&Town, usize)> {
    let shelf = world.get_resource::<Shelf>().map(|s| s.0.iter()).into_iter().flatten();
    let now = world.get_resource::<Town>();
    now.into_iter().chain(shelf).find_map(|t| Some((t, t.lords.iter().position(|l| l.id == player)?)))
}

/// How a town stands, for the panel and a script. A match just loaded has none
/// to show until its first turn, so nothing that decides anything may ask.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    pub people: i32,
    pub beds: i32,
    pub callings: [i32; CALLINGS],
    /// Most the stores hold of any one good.
    pub room: i32,
    /// Everyone at rest: who, and why.
    pub resting: Vec<(u64, Wait)>,
    /// Every building where nothing gets done: which, and why.
    pub held_up: Vec<(u64, Wait)>,
    /// What the town wants and has near a store, with no way to it.
    pub cut_off: Vec<NodeKind>,
}

/// Reads only. As of the last work tick, a fifth of a second ago at most.
pub fn ledger(world: &World, player: u64) -> Ledger {
    let mut out = Ledger::default();
    let Some((town, l)) = town_of(world, player) else { return out };
    out.room = town.lords[l].room;
    out.cut_off.extend(town.cut_off.iter().filter(|c| c.0 == player).map(|c| c.1));
    for h in town.hands.iter().filter(|h| h.lord == l) {
        out.people += 1;
        out.callings[h.s.calling as usize] += 1;
        out.resting.extend(h.s.wait.map(|w| (h.id, w)));
    }
    for (n, p) in town.places.iter().enumerate().filter(|(_, p)| p.lord == l) {
        if p.b.standing() {
            out.beds += beds(p.b.kind, p.b.level);
        }
        let nobody = (p.hands == 0).then_some(if p.feared { Wait::Enemy } else { Wait::NoHands });
        let why = if p.raising.is_some() {
            if p.labour_ready() > Fx::ZERO { nobody } else { p.lacks.or(nobody) }
        } else if p.shop.is_some() {
            town.shop_waits(n).or(nobody)
        } else if p.yard {
            let here = town.hands.iter().filter(|h| h.s.errand == Errand::Enlisting { at: p.id }).count();
            let short = get::<Yard>(world, p.id).map_or(0, |y| super::muster::people_short(y, here as i32));
            (short > 0).then_some(if p.feared { Wait::Enemy } else { Wait::NeedsPeople(short) })
        } else {
            nobody.filter(|_| p.field.is_some())
        };
        out.held_up.extend(why.map(|w| (p.id, w)));
    }
    out
}

const _: () = assert!(TICKS_PER_SECOND == 4 * PER_SEC as u64);
