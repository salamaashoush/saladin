//! What every townsman does with his next fifth of a second. The board shares
//! people out among the callings; each then finds his own place, does the work
//! and carries the result where it is wanted. Nobody rests without a `Wait`.

use crate::*;
use bevy_platform::collections::HashMap;
use saladin_sim::farming::{REAP_SECS, sheaf};
use saladin_sim::flow::{Aim, Flow, Piece, TILE, Walk};
use saladin_sim::labour::*;
use saladin_sim::structures::{Footing, Pen, Recipe};
use saladin_sim::{
    BuildState, BuildingKind, Domain, Fx, Good, Goods, NodeKind, Tile, dist2, fx, hash2_u32, placement,
};

pub(super) const WORK_DT: Fx = fx!("0.2");
const PER_SEC: u16 = 5;
/// Work ticks before somebody who found nothing looks again.
const LOOK_AGAIN: u16 = PER_SEC;
/// Work ticks between two looks at the whole board.
const BOARD: u64 = 5;
const TEND_SECS: u16 = 8;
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
    glad: bool,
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
    /// People whose work is here, and those building here at this moment.
    pub hands: u8,
    pub crew: i32,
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

    fn elbow_room(&self) -> u8 {
        if self.b.def().pen == Pen::Line { PIECE_HANDS } else { SITE_HANDS }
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

/// How far from a store, which node, where, and from which store.
type Deposit = (Fx, u64, Tile, usize);

/// Everything the town systems share within one tick. Read afresh every time, so
/// it is no more state than a local variable; it is kept only for its buffers.
#[derive(Resource, Default)]
pub(super) struct Town {
    pub flow: Flow,
    works: Option<u32>,
    pub lords: Vec<Lord>,
    /// By id.
    pub places: Vec<Place>,
    /// Lord and place.
    stores: Vec<(usize, usize)>,
    pub hands: Vec<Hand>,
    /// Deposits in reach of a store, by lord and kind, gathered when first asked for.
    near: Vec<(usize, NodeKind, Vec<Deposit>)>,
    at_node: HashMap<u64, u8>,
    foes: Vec<(u8, V2)>,
}

pub(super) fn work(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let tick = world.resource::<Tick>().0;
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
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
    world.insert_resource(town);
}

fn piece_of(b: &Building, team: u8, open: bool) -> Piece {
    match (b.state, b.def().footing) {
        (BuildState::Rubble, _) => Piece::Rubble,
        (BuildState::Blueprint | BuildState::Rising, _) => Piece::Open,
        (_, Footing::Open) if b.kind == BuildingKind::Road => Piece::Road,
        (_, Footing::Open) => Piece::Open,
        (_, Footing::Trench) => Piece::Ditch,
        (_, Footing::Gate(_)) => Piece::Gate { team, open },
        _ => Piece::Solid,
    }
}

impl Town {
    fn read(&mut self, world: &mut World, map: &Map, tick: u64) {
        self.flow.tread(map, tick);
        self.lords.clear();
        self.places.clear();
        self.stores.clear();
        self.hands.clear();
        self.at_node.clear();
        self.foes.clear();
        self.near.clear();
        let mood_on = world.resource::<Match>().rules.has(Rules::MOOD);
        for (id, entity, r, t, p, m) in world.query::<(&GameId, Entity, &Realm, &Treasury, &Policy, &Mood)>().iter(world) {
            self.lords.push(Lord {
                id: id.0,
                entity,
                team: r.team,
                goods: t.0,
                before: t.0,
                policy: *p,
                glad: mood_on && m.0 >= GLAD,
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
        let version = world.resource::<Works>().version;
        if self.works != Some(version) {
            self.works = Some(version);
            let lords = &self.lords;
            let team = |o: u64| lords.iter().find(|l| l.id == o).map_or(works::NEUTRAL, |l| l.team);
            let mut all = world.query::<(&Owner, &Building, Option<&Gate>)>();
            self.flow.rebuild(map, all.iter(world).flat_map(|(o, b, g)| {
                let piece = piece_of(b, team(o.0), g.is_some_and(|g| g.open));
                b.tiles().map(move |t| (t, piece))
            }));
        }
        type Row<'a> = (
            (&'a GameId, Entity, &'a Owner, &'a Building, &'a Health),
            (Option<&'a Raising>, Option<&'a Workshop>, Option<&'a Field>, Has<Yard>),
            (Option<&'a Struck>, Has<Burning>),
        );
        let tick = world.resource::<Tick>().0;
        for ((id, entity, o, b, hp), (raising, shop, field, yard), (struck, burning)) in world.query::<Row>().iter(world) {
            let quiet = b.def().pen == Pen::Line && raising.is_none() && hp.hp >= hp.max;
            let Some(lord) = self.lords.iter().position(|l| l.id == o.0) else { continue };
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
                crew: 0,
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
            lord.farms += i32::from(p.field.is_some());
            lord.mills += i32::from(p.b.kind == BuildingKind::Mill && p.shop.is_some_and(|s| !s.paused));
            lord.bread |= p.b.kind == BuildingKind::Bakery && p.shop.is_some_and(|s| !s.paused);
        }
        for l in &mut self.lords {
            l.bread &= l.mills > 0;
        }
        for (id, entity, o, b, s, h) in
            world.query::<(&GameId, Entity, &Owner, &Body, &Settler, Option<&Housed>)>().iter(world)
        {
            let Some(lord) = self.lords.iter().position(|l| l.id == o.0) else { continue };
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
        if self.places.iter().any(Place::damaged) {
            let mut all = world.query::<(&Owner, &Body, &Soldier)>();
            for (o, b, _) in all.iter(world) {
                let team = self.lords.iter().find(|l| l.id == o.0).map_or(works::NEUTRAL, |l| l.team);
                self.foes.push((team, b.pos));
            }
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
    fn cost_of_side(&mut self, map: &Map, team: u8, store: usize, to: Dest) -> Option<u32> {
        let from = self.places[store].dest();
        let mut sides = Vec::with_capacity(24);
        to.goals(&mut sides);
        sides.into_iter().filter_map(|t| self.cost(map, team, from, t)).min()
    }

    fn nearest_store(&self, lord: usize, a: V2, b: V2) -> Option<usize> {
        let far = |s: usize| {
            let c = self.places[s].b.centre();
            saladin_sim::dist(c, a) + saladin_sim::dist(c, b)
        };
        self.stores.iter().filter(|s| s.0 == lord).map(|s| s.1).min_by_key(|&s| (far(s), s))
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
            for (_, _, n) in line {
                let p = &self.places[n];
                let (at, dest) = (p.b.centre(), p.dest());
                let Some(store) = self.nearest_store(l, at, at) else {
                    self.places[n].lacks = Some(Wait::NoStore);
                    continue;
                };
                // Asked of the store's own field, which one look serves for every site.
                if self.cost_of_side(map, self.lords[l].team, store, dest).is_none() {
                    self.places[n].lacks = Some(Wait::NoWay);
                    continue;
                }
                let p = &mut self.places[n];
                let missing = p.missing();
                let begun = p.raising.as_ref().is_some_and(|r| r.paid != Goods::NONE) || p.coming != Goods::NONE;
                let short = stock.lacking(&missing);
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
        if p.hands >= p.elbow_room() {
            return false;
        }
        if p.damaged() {
            return p.hands < 2 && p.calm && !self.in_danger(p);
        }
        if !p.open {
            return false;
        }
        // One pair of hands for every ten seconds of labour lying ready.
        let ready = p.labour_ready();
        let goods = &self.lords[p.lord].goods;
        let carry = p.missing().0.iter().zip(goods.0).any(|(m, have)| *m > 0 && have > 0);
        ready > Fx::from_num(10 * i32::from(p.hands)) || (carry && p.hands < p.elbow_room())
    }

    fn in_danger(&self, p: &Place) -> bool {
        let (team, at) = (self.lords[p.lord].team, p.b.centre());
        self.foes.iter().any(|f| saladin_sim::hostile(team, f.0) && dist2(f.1, at) < DANGER * DANGER)
    }

    /// Why a workshop would stand still now, if it would.
    fn shop_waits(&self, n: usize) -> Option<Wait> {
        let p = &self.places[n];
        let (shop, lord) = (p.shop?, &self.lords[p.lord]);
        if shop.paused {
            return Some(Wait::Halted);
        }
        let made = p.recipe().map_or(if p.b.kind == BuildingKind::PitchWorks { Good::Pitch } else { Good::Food }, |r| r.gives.0);
        if made == Good::Flour && !lord.bread {
            return Some(Wait::NeedsWorks(BuildingKind::Bakery));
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
                room[Calling::Farming as usize] += lord.headroom(Good::Food, i32::from(FARM_HANDS));
            } else if p.shop.is_some() {
                room[calling_at(p.b.kind) as usize] += self.shop_calls(n);
            }
            if self.site_calls(n) || p.hands > 0 && (p.open || p.damaged()) {
                let ready = (p.labour_ready() / 10).ceil().to_num::<i32>() + p.missing().0.iter().sum::<i32>() / CART;
                room[Calling::Building as usize] += ready.clamp(1, i32::from(p.elbow_room()));
            }
        }
        for kind in [NodeKind::Timber, NodeKind::Stone, NodeKind::Iron, NodeKind::Gold, NodeKind::Herd] {
            let good = haul(kind).0;
            let useful = kind != NodeKind::Iron || self.wants_iron(l);
            if useful && !self.lords[l].full(good) && self.pick_node(world, map, l, kind).is_some() {
                let places = if kind == NodeKind::Herd { 6 } else { 60 };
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
        while let Some(to) = short(&count) {
            let calls = self.where_needed(l, Calling::ALL[to]);
            let free = |h: &Hand| {
                let from = h.s.calling as usize;
                h.lord == l && count[from] > want[from] && can_change(&h.s) && h.host == 0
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
                Calling::Farming => p.field.is_some() && p.hands == 0,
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

    fn look_round(&mut self, world: &mut World, l: usize, kind: NodeKind) -> usize {
        if let Some(n) = self.near.iter().position(|n| (n.0, n.1) == (l, kind)) {
            return n;
        }
        let stores: Vec<(V2, usize)> =
            self.stores.iter().filter(|s| s.0 == l).map(|s| (self.places[s.1].b.centre(), s.1)).collect();
        let mut found: Vec<Deposit> = world
            .query::<(&GameId, &Node)>()
            .iter(world)
            .filter(|(_, n)| n.kind == kind && n.left > 0)
            .filter_map(|(id, n)| {
                let (d, store) = stores.iter().map(|s| (dist2(s.0, n.at), s.1)).min()?;
                (d <= GATHER_REACH * GATHER_REACH).then_some((d, id.0, Tile::under(n.at), store))
            })
            .collect();
        found.sort_unstable();
        self.near.push((l, kind, found));
        self.near.len() - 1
    }

    /// The deposit whose goods come home soonest.
    fn pick_node(&mut self, world: &mut World, map: &Map, l: usize, kind: NodeKind) -> Option<(u64, Tile)> {
        let near = self.look_round(world, l, kind);
        let mut best = [(0, Tile::new(0, 0), 0); LOOK_AT];
        let mut seen = 0;
        for &(_, id, t, store) in &self.near[near].2 {
            // Somebody may have finished it since the list was made.
            let free = self.at_node.get(&id).is_none_or(|&n| n < NODE_HANDS);
            if free && get::<Node>(world, id).is_some_and(|n| n.left > 0) {
                best[seen] = (id, t, store);
                seen += 1;
                if seen == LOOK_AT {
                    break;
                }
            }
        }
        let team = self.lords[l].team;
        best[..seen]
            .iter()
            .filter_map(|&(id, t, store)| Some((self.cost_of_side(map, team, store, Dest::Spot(id, t))?, id, t)))
            .filter(|b| b.0 <= WORTH_GOING)
            .min()
            .map(|(_, id, t)| (id, t))
    }

    fn act(&mut self, world: &mut World, map: &Map, tick: u64, h: &mut Hand) {
        let l = h.lord;
        if let Errand::Enlisting { at } = h.s.errand {
            return self.go_in(world, map, h, at);
        }
        if self.lords[l].policy.alarm {
            if h.s.errand != Errand::Sheltering {
                self.count(h, -1);
                h.s = Settler { errand: Errand::Sheltering, pinned: h.s.pinned, work: if h.s.pinned { h.s.work } else { 0 }, calling: h.s.calling, load: h.s.load, ..Settler::default() };
                self.count(h, 1);
            }
            if h.host != 0 {
                return;
            }
            let near = self.nearest_store(l, h.body.pos, h.body.pos);
            let keep = self.places.iter().position(|p| p.lord == l && p.b.kind == BuildingKind::Keep && p.b.standing());
            let Some(shelter) = keep.or(near) else {
                h.s.wait = Some(Wait::NoStore);
                return;
            };
            return self.go_in(world, map, h, self.places[shelter].id);
        }
        if h.s.errand == Errand::Sheltering {
            self.come_out(world, h);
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
            Errand::Sheltering | Errand::Enlisting { .. } => {}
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
        match self.flow.walk(map, aim, |g| to.goals(g), h.body.pos, lane(h.id), SETTLER_SPEED * WORK_DT) {
            Walk::There => {
                h.s.wait = None;
                true
            }
            Walk::Step(p) => {
                Self::stride(h, p);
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
        let mut best: Option<(u32, u64)> = None;
        let mut any = false;
        for n in 0..self.places.len() {
            let p = &self.places[n];
            if p.lord != l || !p.b.standing() {
                continue;
            }
            let store = p.b.def().store;
            let made_here = p.recipe().is_some_and(|r| r.gives.0 == good);
            let shop = !store && !made_here && p.wants(good) >= amount.min(8) && (good != Good::Grain || self.lords[l].bread);
            if !store && !shop {
                continue;
            }
            any = true;
            let crow = (saladin_sim::dist(p.b.centre(), h.body.pos) * i64::from(TILE)).to_num::<u32>() / 2;
            if best.is_some_and(|b| crow > b.0 + STRAIGHT_TO_SHOP + 2 * TILE) {
                continue;
            }
            let (id, dest) = (p.id, p.dest());
            let Some(d) = self.cost(map, team, dest, here) else { continue };
            let rank = if shop { d.saturating_sub(STRAIGHT_TO_SHOP) } else { d };
            if best.is_none_or(|b| (rank, id) < b) {
                best = Some((rank, id));
            }
        }
        best.map(|b| b.1).ok_or(if any { Wait::NoWay } else { Wait::NoStore })
    }

    fn carry_off(&mut self, map: &Map, h: &mut Hand) {
        let Some((good, n)) = h.s.load else { return };
        // A builder with something left over looks first for a site that wants it.
        if h.s.calling == Calling::Building
            && let Some(site) = self.site_for(h, Some(good))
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
            Calling::Building => self.site_for(h, None).map(|n| self.places[n].id).ok_or_else(|| self.why_no_site(l)),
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
        self.pick_node(world, map, l, kind).map(|n| n.0).ok_or(Wait::NoDeposit(kind))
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
                Err(e) => why = e,
            }
        }
        Err(why)
    }

    /// Farmers a field may have, so that every field is tended before any is crowded.
    fn field_share(&self, l: usize) -> u8 {
        let lord = &self.lords[l];
        ((lord.farmers + lord.farms - 1) / lord.farms.max(1)).clamp(1, i32::from(FARM_HANDS)) as u8
    }

    fn find_field(&mut self, world: &mut World, map: &Map, h: &Hand) -> Result<u64, Wait> {
        let l = h.lord;
        if self.lords[l].full(Good::Food) {
            return Err(Wait::Full(Good::Food));
        }
        let share = self.field_share(l);
        let field = self
            .places
            .iter()
            .filter(|p| p.lord == l && p.b.standing() && p.hands < FARM_HANDS)
            .filter_map(|p| {
                let ripe = p.field?.ripe;
                let crowded = p.hands >= share + u8::from(ripe);
                Some((crowded, p.hands, !ripe, dist2(p.b.centre(), h.body.pos), p.id))
            })
            .min();
        if let Some(f) = field {
            return Ok(f.4);
        }
        let boats = (0..self.places.len()).find(|&n| {
            let p = &self.places[n];
            p.lord == l && p.b.kind == BuildingKind::Fishery && i32::from(p.hands) < self.shop_calls(n)
        });
        if let Some(n) = boats {
            return Ok(self.places[n].id);
        }
        self.find_node(world, map, l, NodeKind::Herd)
            .map_err(|_| if self.lords[l].farms > 0 { Wait::NoPlace } else { Wait::NeedsWorks(BuildingKind::Farm) })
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
        self.places.iter().filter(|p| p.lord == l).find_map(|p| p.lacks).unwrap_or(Wait::NoPlace)
    }

    /// The next site for a builder: in drawing order, and along one drawn line
    /// from where he stands.
    fn site_for(&self, h: &Hand, with: Option<Good>) -> Option<usize> {
        (0..self.places.len())
            .filter(|&n| {
                let p = &self.places[n];
                p.lord == h.lord
                    && match with {
                        Some(g) => p.open && p.hands < p.elbow_room() && p.missing().get(g) > 0,
                        None => self.site_calls(n),
                    }
            })
            .min_by_key(|&n| {
                let p = &self.places[n];
                let (turn, batch) = p.raising.as_ref().map_or((1, 0), |r| (r.turn, r.batch));
                (turn, batch, dist2(p.b.centre(), h.body.pos), p.id)
            })
    }

    /// Send a builder for material if the site can use some, or straight to the
    /// site if there is labour lying ready.
    fn start_site(&mut self, map: &Map, h: &mut Hand, p: usize) -> bool {
        let place = &self.places[p];
        let missing = place.missing();
        let goods = self.lords[h.lord].goods;
        let good = Good::ALL.iter().copied().filter(|&g| missing.get(g) > 0 && goods.get(g) > 0).max_by_key(|&g| (missing.get(g), std::cmp::Reverse(g)));
        let others = i32::from(place.hands) - 1;
        let Some(good) = good.filter(|_| place.open && place.labour_ready() <= Fx::from_num(6 * others.max(0) + 3)) else {
            return false;
        };
        let to = place.b.centre();
        let Some(store) = self.nearest_store(h.lord, h.body.pos, to) else { return false };
        if self.cost(map, self.lords[h.lord].team, self.places[store].dest(), Tile::under(h.body.pos)).is_none() {
            return false;
        }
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
            let site = place.raising.is_some() || place.damaged();
            let calling = if site { Calling::Building } else { calling_at(place.b.kind) };
            if !site && place.shop.is_none() && place.field.is_none() {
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
        let secs = if self.lords[l].glad { secs * 10 / 11 } else { secs };
        (secs * i64::from(PER_SEC)).round().to_num::<u16>().max(1)
    }

    fn at_work(&mut self, world: &mut World, map: &Map, tick: u64, h: &mut Hand) {
        let Some(p) = self.place(h.s.work) else { return self.at_node(world, map, h) };
        let place = &self.places[p];
        if place.raising.is_some() && h.s.calling == Calling::Building {
            self.at_site(map, h, p);
        } else if place.damaged() && h.s.calling == Calling::Building {
            self.mend(h, p);
        } else if place.field.is_some() && h.s.calling == Calling::Farming {
            self.at_field(map, tick, h, p);
        } else if place.shop.is_some() && h.s.calling == calling_at(place.b.kind) {
            self.at_shop(world, map, h, p);
        } else {
            self.dismiss(h);
        }
    }

    fn at_node(&mut self, world: &mut World, map: &Map, h: &mut Hand) {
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
        self.lords[h.lord].gathered += got as u64;
        h.s.load = Some((good, got));
        self.carry_off(map, h);
    }

    fn at_field(&mut self, map: &Map, tick: u64, h: &mut Hand, p: usize) {
        let l = h.lord;
        let field = self.places[p].field.expect("a farm has one");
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
                let got = sheaf(field.cap).min(field.crop);
                let place = &mut self.places[p];
                place.changed = true;
                let f = place.field.as_mut().expect("read above");
                f.crop -= got;
                if f.crop == 0 {
                    (f.ripe, f.standing) = (false, 0);
                }
                self.lords[l].gathered += got as u64;
                h.s.load = Some((Good::Grain, got));
                return self.carry_off(map, h);
            }
        }
        if self.places[p].hands > self.field_share(l) + u8::from(field.ripe) && !h.s.pinned {
            return self.dismiss(h);
        }
        h.s.timer = if field.ripe { self.takes(l, REAP_SECS) } else { TEND_SECS * PER_SEC / 4 };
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
            h.body.heading = saladin_sim::formation::heading_of(place.b.centre().sub(h.body.pos));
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
            if h.s.pinned || self.site_for(h, None).is_none() {
                return;
            }
        }
        self.dismiss(h);
    }

    /// A tenth of the hurt at a time, for half the price of what is mended.
    fn mend(&mut self, h: &mut Hand, p: usize) {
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
        let glad = self.lords[h.lord].glad;
        let place = &mut self.places[p];
        let shop = place.shop.as_mut().expect("a workshop has one");
        h.body.heading = saladin_sim::formation::heading_of(place.b.centre().sub(h.body.pos));
        // A turn begun is a turn finished.
        if shop.progress > Fx::ZERO && h.s.timer == 1 && !shop.paused {
            place.changed = true;
            h.s.wait = None;
            shop.progress += if glad { WORK_DT * 11 / 10 } else { WORK_DT };
            let (secs, made) = match &place.b.def().recipe {
                Some(r) => (r.secs, r.gives.1),
                None => (haul(quarry(place.b.kind)).2, 0),
            };
            if shop.progress < secs {
                return;
            }
            shop.progress = Fx::ZERO;
            h.s.timer = 0;
            let made = if made > 0 { made } else { self.catch(world, h.lord, p) };
            self.places[p].shop.as_mut().expect("read above").output += made;
        }
        if h.s.timer == 1 {
            h.s.timer = 0;
        }
        // Two boats fish side by side; two millers cannot share a stone.
        self.places[p].busy = self.places[p].recipe().is_some() && self.hands.iter().any(|o| o.id != h.id && o.s.work == h.s.work && o.s.errand == Errand::Working && o.s.timer == 1);
        self.next_at_shop(map, h, p);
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
                if q.lord != l || !q.b.standing() {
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
            if shift || self.lords[h.lord].full(haul(mine).0) {
                return self.dismiss(h);
            }
        }
        h.s.errand = Errand::ToWork;
    }

    /// What the boats or the seep give in one turn.
    fn catch(&mut self, world: &mut World, l: usize, p: usize) -> i32 {
        let place = &self.places[p];
        let (kind, at) = (quarry(place.b.kind), place.b.centre());
        let reach = if kind == NodeKind::Fish { FISHING_REACH } else { placement::DEPOSIT_REACH };
        let mut all = world.query::<(&GameId, &mut Node)>();
        let best = all
            .iter(world)
            .filter(|(_, n)| n.kind == kind && n.left > 0 && dist2(n.at, at) <= reach * reach)
            .map(|(id, n)| (std::cmp::Reverse(n.left), id.0))
            .min();
        let Some((_, id)) = best else { return if kind == NodeKind::Fish { POOR_CATCH } else { 0 } };
        let mut n = get_mut::<Node>(world, id).expect("just listed");
        let got = haul(kind).1.min(n.left);
        n.left -= got;
        self.lords[l].gathered += got as u64;
        if kind == NodeKind::Fish { got.max(POOR_CATCH) } else { got }
    }
}

/// Half the width of a person to one side or the other, always the same for him.
fn lane(id: u64) -> V2 {
    let h = hash2_u32(id as i32, 0, 0x1a9e);
    let part = |v: u32| (Fx::from_num(v % 5) - Fx::from_num(2)) / 8;
    V2::new(part(h), part(h >> 8))
}

/// The deposit a workshop without a recipe lives on.
fn quarry(kind: BuildingKind) -> NodeKind {
    if kind == BuildingKind::PitchWorks { NodeKind::Pitch } else { NodeKind::Fish }
}

/// Whether taking him off his work now would waste nothing.
fn can_change(s: &Settler) -> bool {
    !s.pinned
        && s.load.is_none()
        && matches!(s.errand, Errand::Idle | Errand::ToWork | Errand::Working)
        && (s.wait.is_some() || s.errand != Errand::Working || s.calling != Calling::Craft)
}

/// How a town stands, for the panel, the bot and a script.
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
}

/// Reads only. As of the last work tick, a fifth of a second ago at most.
pub fn ledger(world: &World, player: u64) -> Ledger {
    let mut out = Ledger::default();
    let Some(town) = world.get_resource::<Town>() else { return out };
    let Some(l) = town.lords.iter().position(|l| l.id == player) else { return out };
    out.room = town.lords[l].room;
    for h in town.hands.iter().filter(|h| h.lord == l) {
        out.people += 1;
        out.callings[h.s.calling as usize] += 1;
        out.resting.extend(h.s.wait.map(|w| (h.id, w)));
    }
    for (n, p) in town.places.iter().enumerate().filter(|(_, p)| p.lord == l) {
        if p.b.standing() {
            out.beds += p.b.def().houses;
        }
        let nobody = (p.hands == 0).then_some(Wait::NoHands);
        let why = if p.raising.is_some() {
            if p.labour_ready() > Fx::ZERO { nobody } else { p.lacks.or(nobody) }
        } else if p.shop.is_some() {
            town.shop_waits(n).or(nobody)
        } else if p.yard {
            let here = town.hands.iter().filter(|h| h.s.errand == Errand::Enlisting { at: p.id }).count();
            let short = get::<Yard>(world, p.id).map_or(0, |y| super::muster::people_short(y, here as i32));
            (short > 0).then_some(Wait::NeedsPeople(short))
        } else {
            nobody.filter(|_| p.field.is_some())
        };
        out.held_up.extend(why.map(|w| (p.id, w)));
    }
    out
}

const _: () = assert!(TICKS_PER_SECOND == 4 * PER_SEC as u64);
