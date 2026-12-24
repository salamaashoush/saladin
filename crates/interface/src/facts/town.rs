use super::{Book, Gather, Me, turn};
use crate::words;
use bevy::prelude::*;
use bevy::platform::collections::HashMap;
use saladin_protocol::commands::{prospect, strength_led};
use saladin_protocol::systems::{Ledger, ledger};
use saladin_protocol::{Building, Feast, GameId, Mood, Owner, Policy, Prices, Raising, Realm, TICKS_PER_SECOND, Tick, Treasury, Works};
use saladin_sim::goods::GOODS;
use saladin_sim::labour::{CALLINGS, calling_at, calling_for};
use saladin_sim::mood::{FEAST, PRIDE, SERVICES, eaten, mood_target, taxed};
use saladin_sim::prospect::Effect;
use saladin_sim::{BuildingKind, Calling, Fx, Good, Goods, NodeKind, Ration, Tax, Wait, structure_def};
use std::collections::VecDeque;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TownSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stock {
    pub amount: i32,
    pub room: i32,
    /// Units a minute that came in, and that went out.
    pub gain: i32,
    pub loss: i32,
}

impl Stock {
    pub fn net(&self) -> i32 {
        self.gain - self.loss
    }

    /// Seconds until it is gone, at this rate.
    pub fn lasts(&self) -> Option<i32> {
        (self.net() < 0).then(|| self.amount * 60 / -self.net())
    }
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct TownFacts {
    pub stock: [Stock; GOODS],
    /// Goods this town has any business with yet.
    pub shown: [bool; GOODS],
    /// Why each good does not come in, where it is short.
    pub short: [Option<String>; GOODS],
    pub people: i32,
    pub beds: i32,
    pub callings: [i32; CALLINGS],
    pub policy: Policy,
    pub mood: i32,
    /// Where the mood is heading, and what pulls it.
    pub mood_to: i32,
    /// Homes, how many of them each of `SERVICES` reaches, and how many lie
    /// in smoke.
    pub homes: i32,
    pub served: [i32; SERVICES.len()],
    pub smoked: i32,
    /// Mood won by a great work, and seconds a feast has still to run.
    pub pride: i32,
    pub feast: i32,
    pub prices: Prices,
    pub idle: Vec<(Wait, i32)>,
    pub held_up: Vec<(u64, BuildingKind, Wait)>,
    pub keep: u8,
    pub cap: i32,
    /// Standing pieces of each kind, and pieces being raised.
    pub standing: Vec<i32>,
    pub rising: Vec<i32>,
}

/// What a mood that is made of shares of the homes gains or loses by them.
pub fn care(part: i32, homes: i32) -> i32 {
    mood_of([part, 0, 0, 0], 0, homes) - mood_of([0; 4], 0, homes)
}

pub fn smoke(part: i32, homes: i32) -> i32 {
    mood_of([0; 4], part, homes) - mood_of([0; 4], 0, homes)
}

fn mood_of(served: [i32; SERVICES.len()], smoked: i32, homes: i32) -> i32 {
    mood_at(Ration::Full, Tax::Light, served, smoked, homes)
}

fn mood_at(ration: Ration, tax: Tax, served: [i32; SERVICES.len()], smoked: i32, homes: i32) -> i32 {
    let part = |n: i32| Fx::from_num(n) / Fx::from_num(homes.max(1));
    mood_target(ration, tax, served.map(part), part(smoked))
}

impl TownFacts {
    pub fn goods(&self) -> Goods {
        Goods(self.stock.map(|s| s.amount))
    }

    pub fn has(&self, kind: BuildingKind) -> bool {
        self.standing.get(kind as usize).is_some_and(|&n| n > 0)
    }

    pub fn waiting(&self) -> i32 {
        self.idle.iter().map(|(_, n)| n).sum()
    }

    pub fn eats(&self) -> i32 {
        eaten(self.policy.ration, self.people)
    }

    /// Gold a minute from tax.
    pub fn tax(&self) -> i32 {
        taxed(self.policy.tax, self.people) / 10
    }
}

/// A minute of what came and went, in slices of two seconds.
#[derive(Resource, Default)]
pub struct Meter {
    /// Whose stores it measures.
    of: u64,
    last: Option<(u64, Goods)>,
    slices: VecDeque<([i32; GOODS], [i32; GOODS])>,
    started: u64,
}

const SLICE: u64 = 2 * TICKS_PER_SECOND;
const SLICES: usize = 30;

impl Meter {
    pub fn read(&mut self, now: u64, stock: &Goods) {
        let Some((then, before)) = self.last.replace((now, *stock)) else {
            self.started = now / SLICE;
            self.slices.push_back(default());
            return;
        };
        if now < then {
            *self = Meter { of: self.of, last: self.last, ..default() };
            self.started = now / SLICE;
            self.slices.push_back(default());
            return;
        }
        for _ in then / SLICE..now / SLICE {
            self.slices.push_back(default());
        }
        while self.slices.len() > SLICES {
            self.slices.pop_front();
        }
        let slice = self.slices.back_mut().expect("one is always open");
        for i in 0..GOODS {
            let d = stock.0[i] - before.0[i];
            if d > 0 { slice.0[i] += d } else { slice.1[i] -= d }
        }
    }

    /// Gain and loss of one good, a minute.
    pub fn rate(&self, i: usize) -> (i32, i32) {
        // A few seconds say nothing yet about a minute.
        let n = self.slices.len().max(5) as i32;
        let sum = self.slices.iter().fold((0, 0), |a, s| (a.0 + s.0[i], a.1 + s.1[i]));
        (sum.0 * SLICES as i32 / n, sum.1 * SLICES as i32 / n)
    }
}

/// What the town's own books say, read less often: it walks the whole town.
#[derive(Resource, Clone, Default, PartialEq)]
struct Books {
    ledger: Ledger,
    cap: i32,
    of: u64,
    homes: HashMap<u64, Comfort>,
    /// The home that was looked at last, and how many are still to be looked at
    /// again since something was built or fell.
    last: u64,
    left: usize,
    works: Option<u32>,
}

/// What reaches one home.
#[derive(Clone, Copy, Default, PartialEq)]
struct Comfort {
    served: [bool; SERVICES.len()],
    smoked: bool,
}

/// Every way from a home is walked to find this out, so of the homes that were
/// seen before only one is looked at each time, and none while nothing is built.
fn look_in(world: &mut World, books: &mut Books) {
    let me = books.of;
    let works = world.get_resource::<Works>().map(|w| w.version);
    let mut all = world.query::<(&GameId, &Owner, &Building)>();
    let mut stand: Vec<(u64, Building)> = all
        .iter(world)
        .filter(|(_, o, b)| o.0 == me && b.standing() && b.kind == BuildingKind::House)
        .map(|(id, _, b)| (id.0, *b))
        .collect();
    stand.sort_unstable_by_key(|h| h.0);
    if books.works != works {
        (books.works, books.left) = (works, stand.len());
    }
    books.homes.retain(|id, _| stand.iter().any(|h| h.0 == *id));
    let next = stand.iter().find(|h| h.0 > books.last).or(stand.first()).map(|h| h.0);
    let again = next.filter(|_| books.left > 0);
    books.last = again.unwrap_or(books.last);
    books.left = books.left.saturating_sub(1);
    for (id, b) in stand {
        if Some(id) == again || !books.homes.contains_key(&id) {
            books.homes.insert(id, comfort(world, me, &b));
        }
    }
}

fn comfort(world: &World, me: u64, home: &Building) -> Comfort {
    let mut now = Comfort::default();
    for effect in prospect(world, me, BuildingKind::House, home.at, home.facing) {
        match effect {
            Effect::Served(kind) => {
                if let Some(i) = SERVICES.iter().position(|s| *s == kind) {
                    now.served[i] = true;
                }
            }
            Effect::Fouled(_) => now.smoked = true,
            _ => {}
        }
    }
    now
}

fn read_books(world: &mut World) {
    let me = world.resource::<Me>().id;
    let cap = strength_led(world, me).1.to_num();
    let was = world.resource::<Books>();
    let mut books = if was.of == me { was.clone() } else { Books { of: me, ..default() } };
    look_in(world, &mut books);
    (books.ledger, books.cap) = (ledger(world, me), cap);
    world.resource_mut::<Books>().set_if_neq(books);
}

type Purse = (&'static GameId, &'static Treasury, &'static Policy, &'static Mood, &'static Prices, &'static Feast);

fn gather(
    me: Res<Me>,
    tick: Res<Tick>,
    books: Res<Books>,
    realms: Query<Purse, With<Realm>>,
    pieces: Query<(&GameId, &Owner, &Building, Has<Raising>)>,
    mut meter: ResMut<Meter>,
    mut facts: ResMut<TownFacts>,
) {
    let Some((_, stock, policy, mood, prices, feast)) = realms.iter().find(|r| r.0.0 == me.id) else { return };
    let another = meter.of != me.id;
    if another {
        *meter = Meter { of: me.id, ..default() };
    }
    meter.read(tick.0, &stock.0);
    let mut standing = vec![0; BuildingKind::ALL.len()];
    let mut rising = standing.clone();
    let mut keep = 0;
    let mut pride = 0;
    for (.., b, raising) in pieces.iter().filter(|(_, o, ..)| o.0 == me.id) {
        if b.standing() {
            standing[b.kind as usize] += 1;
            if b.kind == BuildingKind::Keep {
                keep = b.level;
            }
            if b.kind == BuildingKind::GreatWork {
                pride += i32::from(b.level) * PRIDE;
            }
        }
        if raising || !b.standing() {
            rising[b.kind as usize] += 1;
        }
    }
    let (homes, books, cap) = (&books.homes, &books.ledger, books.cap);
    let mut idle: Vec<(Wait, i32)> = Vec::new();
    for (_, w) in &books.resting {
        match idle.iter_mut().find(|(k, _)| k == w) {
            Some((_, n)) => *n += 1,
            None => idle.push((*w, 1)),
        }
    }
    idle.sort_by_key(|(_, n)| -n);
    let mut next = TownFacts {
        policy: *policy,
        mood: mood.0,
        prices: *prices,
        people: books.people,
        beds: books.beds,
        callings: books.callings,
        idle,
        held_up: books.held_up.iter().filter_map(|(id, w)| Some((*id, pieces.iter().find(|p| p.0.0 == *id)?.2.kind, *w))).collect(),
        keep,
        cap,
        standing,
        rising,
        homes: homes.len() as i32,
        pride,
        feast: (feast.0.saturating_sub(tick.0) / TICKS_PER_SECOND) as i32,
        ..default()
    };
    // A service that is only planned comforts nobody yet.
    next.served = std::array::from_fn(|i| if next.has(SERVICES[i]) { homes.values().filter(|h| h.served[i]).count() as i32 } else { 0 });
    next.smoked = homes.values().filter(|h| h.smoked).count() as i32;
    let larder: i32 = [Good::Food, Good::Grain, Good::Flour].iter().map(|&g| stock.0.get(g)).sum();
    let ration = if larder == 0 { Ration::None } else { policy.ration };
    let cheer = pride + if next.feast > 0 { FEAST } else { 0 };
    next.mood_to = (mood_at(ration, policy.tax, next.served, next.smoked, next.homes) + cheer).min(100);
    for &good in Good::ALL {
        let i = good as usize;
        let (gain, loss) = meter.rate(i);
        next.stock[i] = Stock { amount: stock.0.0[i], room: if good == Good::Gold { 0 } else { books.room }, gain, loss };
    }
    for &good in Good::ALL {
        let i = good as usize;
        next.shown[i] = !another && facts.shown[i] || belongs(good, &next);
        next.short[i] = why_short(good, &next);
    }
    facts.set_if_neq(next);
}

/// Four goods are there from the start. The rest appear when they matter.
fn belongs(good: Good, f: &TownFacts) -> bool {
    use BuildingKind::{Bakery, Barracks, Farm, Mill, PitchWorks, Smithy};
    if f.stock[good as usize].amount > 0 {
        return true;
    }
    match good {
        Good::Wood | Good::Stone | Good::Gold | Good::Food => true,
        Good::Grain => f.has(Farm) || f.has(Mill),
        Good::Flour => f.has(Mill) || f.has(Bakery),
        Good::Iron | Good::Arms => f.has(Smithy) || f.has(Barracks),
        Good::Pitch => f.has(PitchWorks),
    }
}

/// The one thing to put right, for a good that is low and not coming in.
pub fn why_short(good: Good, f: &TownFacts) -> Option<String> {
    let s = f.stock[good as usize];
    if s.room > 0 && s.amount >= s.room {
        return Some("The stores are full. Build another Store.".into());
    }
    let low = s.amount < 60 && s.gain < 20;
    let running_out = s.lasts().is_some_and(|t| t < 180);
    if !(low || running_out) || !belongs(good, f) {
        return None;
    }
    let callings = f.policy.labour;
    let nobody = |c: Calling| {
        let (_, name, _) = words::calling(c);
        (callings[c as usize] == 0)
            .then(|| format!("Nobody is set to {}.", name.to_lowercase()))
            .or_else(|| (f.callings[c as usize] == 0).then(|| format!("No hands are free for {}.", name.to_lowercase())))
    };
    let idle = |want: &dyn Fn(&Wait) -> bool| f.idle.iter().map(|(w, _)| w).chain(f.held_up.iter().map(|(.., w)| w)).any(want);
    let dig = |kind: NodeKind| {
        nobody(calling_for(kind)).or_else(|| {
            idle(&|w| *w == Wait::NoDeposit(kind))
                .then(|| format!("No {} within reach of a store. Build a Store nearer.", format!("{kind:?}").to_lowercase()))
        })
    };
    let made = |kind: BuildingKind| {
        let name = structure_def(kind).label;
        if !f.has(kind) {
            return Some(format!("No {name} yet."));
        }
        nobody(calling_at(kind))
    };
    let why = match good {
        Good::Wood => dig(NodeKind::Timber),
        Good::Stone => dig(NodeKind::Stone),
        Good::Iron => dig(NodeKind::Iron),
        Good::Gold => (f.policy.tax == Tax::None).then(|| "You take no tax.".into()).or_else(|| dig(NodeKind::Gold)),
        Good::Grain => made(BuildingKind::Farm),
        Good::Flour => made(BuildingKind::Mill).or_else(|| (f.stock[Good::Grain as usize].amount < 10).then(|| "The Mill has no grain.".into())),
        Good::Food => {
            if f.policy.ration == Ration::Double {
                Some("Double rations eat it.".into())
            } else if !f.has(BuildingKind::Farm) && !f.has(BuildingKind::Fishery) {
                Some("Nobody grows food. Build a Farm.".into())
            } else if f.has(BuildingKind::Farm) && !f.has(BuildingKind::Mill) {
                Some("A Mill and a Bakery would double your bread.".into())
            } else {
                nobody(Calling::Farming)
            }
        }
        Good::Arms => made(BuildingKind::Smithy).or_else(|| (f.stock[Good::Iron as usize].amount < 2).then(|| "The Smithy has no iron.".into())),
        Good::Pitch => made(BuildingKind::PitchWorks),
    };
    why.or_else(|| {
        running_out.then(|| format!("Spent faster than it comes. {} left.", words::clock(s.lasts().unwrap_or(0) as u64 * TICKS_PER_SECOND)))
    })
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<TownFacts>().init_resource::<Meter>().init_resource::<Books>().add_systems(
        Update,
        (read_books.run_if(turn(Book::Ledger)), gather.run_if(turn(Book::Town))).chain().in_set(TownSet).in_set(Gather),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn town() -> TownFacts {
        let mut f = TownFacts { standing: vec![0; BuildingKind::ALL.len()], people: 12, keep: 1, ..default() };
        f.callings = [4, 3, 1, 2, 2];
        f
    }

    #[test]
    fn a_shortage_names_the_one_thing_to_put_right() {
        let mut f = town();
        assert_eq!(why_short(Good::Food, &f).unwrap(), "Nobody grows food. Build a Farm.");
        f.standing[BuildingKind::Farm as usize] = 1;
        assert!(why_short(Good::Food, &f).unwrap().contains("Mill"));
        f.standing[BuildingKind::Barracks as usize] = 1;
        assert_eq!(why_short(Good::Arms, &f).unwrap(), "No Smithy yet.");
        f.policy.labour[Calling::Wood as usize] = 0;
        assert_eq!(why_short(Good::Wood, &f).unwrap(), "Nobody is set to woodcutting.");
        f.stock[Good::Wood as usize] = Stock { amount: 400, room: 400, gain: 0, loss: 0 };
        assert!(why_short(Good::Wood, &f).unwrap().contains("full"));
        f.stock[Good::Wood as usize] = Stock { amount: 300, room: 400, gain: 90, loss: 10 };
        assert_eq!(why_short(Good::Wood, &f), None, "plenty is no shortage");
        assert_eq!(why_short(Good::Pitch, &f), None, "nobody asked for pitch");
    }

    #[test]
    fn the_meter_tells_a_minute_from_what_passes_through() {
        let mut m = Meter::default();
        let mut stock = Goods::NONE;
        for t in 0..60 * TICKS_PER_SECOND {
            if t % 20 == 0 {
                stock.add(Good::Wood, 2);
            }
            if t % 200 == 199 {
                stock.add(Good::Wood, -5);
            }
            m.read(t, &stock);
        }
        let (gain, loss) = m.rate(Good::Wood as usize);
        assert!((115..=122).contains(&gain), "{gain}");
        assert!((28..=32).contains(&loss), "{loss}");
        assert_eq!(m.rate(Good::Stone as usize), (0, 0));
    }
}
