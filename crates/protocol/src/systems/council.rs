use super::sites::{Lay, Side, close_ranks};
use crate::*;
use saladin_sim::cause::{self, CALL_TICKS, calls_due, draw_calls};
use saladin_sim::structures::hp_at;
use saladin_sim::{
    Boon, BuildingKind, Call, CompanyKind, Domain, Faction, Fx, Good, Goods, Moment, company_def, fx, hostile,
};

const FLEET_AFTER: u64 = 60 * TICKS_PER_SECOND;
const EMIRS_STAY: u64 = 300 * TICKS_PER_SECOND;
const LOAN: (i32, i32) = (300, 390);
/// Most gold the Temple takes back in a second.
const LOAN_BACK: i32 = 2;
const MASONS: u64 = 300 * TICKS_PER_SECOND;
const VOW: u64 = 90 * TICKS_PER_SECOND;
const WATER_TRAIN: u64 = 240 * TICKS_PER_SECOND;
const GUIDES: u64 = 180 * TICKS_PER_SECOND;
const FIDAIS_AFTER: u64 = 60 * TICKS_PER_SECOND;
const ALMS: u64 = 4;
const CAPTIVITY: u64 = 180 * TICKS_PER_SECOND;
const GUARD_REACH: Fx = fx!("8");
const GUARDS: Fx = fx!("2");
/// Sites held at once that open the second council without the City.
const WIDE_HOLD: usize = 6;
/// Seconds of raising an askar's own regiment is spared.
const ASKAR_HEAD_START: Fx = fx!("20");

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(sit.in_set(SimSet::Campaign).after(super::caravans::trade));
    schedule.add_systems(
        reveal.after(SimSet::Know).before(SimSet::Think).run_if(super::every(10)).run_if(super::running),
    );
}

impl Council {
    pub fn has(&self, side: Faction, boon: Boon) -> bool {
        self.made.iter().any(|&(m, c)| cause::boon(side, m, c) == boon)
    }
}

impl Cause {
    /// Whether a call that lasts for a while is still in force.
    pub fn under(&self, call: Call, tick: u64) -> bool {
        self.taken.iter().any(|&(c, until)| c == call && tick < until)
    }

    fn free_companies(&self) -> u64 {
        self.taken.iter().filter(|t| t.0 == Call::Alms).map(|t| t.1).sum()
    }
}

fn holds(world: &World, player: u64, boon: Boon) -> bool {
    get::<Council>(world, player)
        .zip(get::<Realm>(world, player))
        .is_some_and(|(c, r)| c.has(r.faction, boon))
}

/// Halls a council's choice has opened beside the ones every realm knows.
pub fn may_raise(world: &World, player: u64, at: BuildingKind, kind: CompanyKind) -> bool {
    match (at, kind) {
        (BuildingKind::Keep, CompanyKind::Mamluks) => holds(world, player, Boon::Askar),
        (BuildingKind::Harbour, CompanyKind::Crossbows) => holds(world, player, Boon::ItalianCompact),
        _ => saladin_sim::structure_def(at).raises.contains(&kind),
    }
}

/// What a company costs this realm today.
pub fn price_now(world: &World, player: u64, kind: CompanyKind) -> Goods {
    let fief = world.try_query::<(&Owner, &Site)>().is_some_and(|mut q| {
        q.iter(world).any(|(o, s)| o.0 == player && s.linked && s.grant == saladin_sim::Grant::Fief)
    });
    let alms = get::<Cause>(world, player).is_some_and(|c| c.free_companies() > 0);
    cause::price_for(kind, |b| holds(world, player, b), fief, alms)
}

/// Note a company paid for: alms run out, and an askar musters from its own
/// barracks. Returns the work already done on it.
pub(crate) fn enlist(world: &mut World, player: u64, kind: CompanyKind) -> Fx {
    if let Some(mut c) = get_mut::<Cause>(world, player)
        && let Some(alms) = c.taken.iter_mut().find(|t| t.0 == Call::Alms && t.1 > 0)
    {
        alms.1 -= 1;
    }
    let askar = kind == CompanyKind::Mamluks && holds(world, player, Boon::Askar);
    if askar { ASKAR_HEAD_START } else { Fx::ZERO }
}

pub(super) fn sit(world: &mut World) {
    let lay = Lay::read(world);
    let rules = world.resource::<Match>().rules;
    for side in lay.sides.iter().filter(|s| !s.fallen) {
        if rules.has(Rules::COUNCIL) {
            convene(world, &lay, side);
        }
        if rules.has(Rules::CALLS) {
            offer(world, side, lay.tick);
            if let Some(call) = get_mut::<Cause>(world, side.id).and_then(|mut c| c.answered.take()) {
                heed(world, &lay, side, call);
            }
            keep_promises(world, &lay, side);
        }
        shore_up(world, side, lay.tick);
    }
    strike(world, &lay);
    release(world, &lay);
    send_home(world, lay.tick);
}

/// Open the council a realm has earned and not yet held.
fn convene(world: &mut World, lay: &Lay, side: &Side) {
    let level = side.seat.and_then(|s| get::<Building>(world, s.id)).map_or(0, |b| b.level);
    let wide = lay.sites.iter().filter(|s| s.1 == side.id).count() >= WIDE_HOLD;
    let hailed = get::<Cause>(world, side.id).is_some_and(|c| c.hailed);
    let Some(mut c) = get_mut::<Council>(world, side.id) else { return };
    if c.open.is_some() {
        return;
    }
    let earned = |m| match m {
        Moment::KeepTwo => level >= 2,
        Moment::HolyCity => hailed || wide,
        Moment::KeepThree => level >= 3,
    };
    let next = Moment::ALL.iter().copied().find(|&m| earned(m) && c.made.iter().all(|x| x.0 != m));
    if next.is_some() {
        c.open = next;
        world.resource_mut::<Chronicle>().0.push(Event::CouncilOpen { player: side.id });
    }
}

fn offer(world: &mut World, side: &Side, tick: u64) {
    let seed = world.resource::<Map>().spec().seed;
    let Some(mut c) = get_mut::<Cause>(world, side.id) else { return };
    if let Some(o) = c.offer {
        if tick >= o.until {
            (c.offer, c.answered) = (None, Some(o.calls[0]));
        }
        return;
    }
    let had = c.taken.len() + usize::from(c.answered.is_some());
    if calls_due(c.left) > had && c.answered.is_none() {
        let used: Vec<Call> = c.taken.iter().map(|t| t.0).collect();
        c.offer = Some(Offer { calls: draw_calls(seed, side.id, had, side.faction, &used), until: tick + CALL_TICKS });
        world.resource_mut::<Chronicle>().0.push(Event::CallOffered { player: side.id });
    }
}

/// Bring an answered call into effect.
fn heed(world: &mut World, lay: &Lay, side: &Side, call: Call) {
    let (me, tick) = (side.id, lay.tick);
    let until = match call {
        Call::Fleet => tick + FLEET_AFTER,
        Call::Loan => {
            grant(world, me, Good::Gold, LOAN.0);
            LOAN.1 as u64
        }
        Call::Masons => tick + MASONS,
        Call::Vow => {
            for b in lay.bands.iter().filter(|b| b.owner == me) {
                if let Some(mut n) = get_mut::<Nerve>(world, b.id) {
                    (n.now, n.broken) = (saladin_sim::nerve::NERVE_MAX, false);
                }
            }
            tick + VOW
        }
        Call::Pilgrims => {
            grant(world, me, Good::Food, 300);
            for _ in 0..10 {
                if let Some(at) = door(world, side) {
                    setup::spawn_settler(world, me, at);
                }
            }
            tick
        }
        Call::Emirs => {
            if let Some(at) = door(world, side) {
                for _ in 0..3 {
                    let id = setup::raise_company(world, me, CompanyKind::Turkmens, 10, at, 0);
                    for (_, man) in commands::men_of(world, id) {
                        world.entity_mut(man).insert(Guest { until: tick + EMIRS_STAY });
                    }
                }
            }
            tick + EMIRS_STAY
        }
        Call::WaterTrain => tick + WATER_TRAIN,
        Call::Guides => tick + GUIDES,
        Call::Fidais => {
            send_fidais(world, lay, side);
            tick + FIDAIS_AFTER
        }
        Call::Alms => ALMS,
    };
    if let Some(mut c) = get_mut::<Cause>(world, me) {
        c.taken.push((call, until));
    }
    if call == Call::Masons {
        shore_up(world, side, tick);
        for (_, mut h) in buildings_of(world, me) {
            h.hp = h.max;
        }
    }
    world.resource_mut::<Chronicle>().0.push(Event::CallTaken { player: me, call });
}

/// Open ground at the seat's door.
fn door(world: &World, side: &Side) -> Option<V2> {
    let map = world.resource::<Map>();
    let works = world.resource::<Works>();
    let seat = saladin_sim::Tile::under(side.seat?.at);
    (-6..=6)
        .flat_map(|dy| (-6..=6).map(move |dx| seat.step(dx, dy)))
        .filter(|t| map.point_clear(Domain::Land, t.centre()) && works.cell(*t).is_none())
        .min_by_key(|t| (saladin_sim::dist2(t.centre(), seat.centre()), *t))
        .map(|t| t.centre())
}

fn grant(world: &mut World, player: u64, good: Good, amount: i32) {
    if let Some(mut t) = get_mut::<Treasury>(world, player) {
        t.0.add(good, amount);
    }
}

fn buildings_of(world: &mut World, player: u64) -> Vec<(Building, Mut<'_, Health>)> {
    let mut all = world.query::<(&Owner, &Building, &mut Health)>();
    all.iter_mut(world).filter(|(o, b, _)| o.0 == player && b.standing()).map(|(_, b, h)| (*b, h)).collect()
}

/// Against the rival with most Cause left, the lower seat when two are level.
fn send_fidais(world: &mut World, lay: &Lay, side: &Side) {
    let target = lay
        .sides
        .iter()
        .filter(|s| !s.fallen && hostile(s.team, side.team))
        .filter_map(|s| Some((get::<Cause>(world, s.id)?.left, s.id)))
        .max_by_key(|&(left, id)| (left, std::cmp::Reverse(id)));
    let Some((_, target)) = target else { return };
    let mut him = world.query::<(Entity, &Owner, &Commander)>();
    let Some(e) = him.iter(world).find(|(_, o, c)| o.0 == target && c.fate == Fate::Free).map(|(e, ..)| e) else {
        return;
    };
    world.entity_mut(e).insert(Marked { by: side.id, at: lay.tick + FIDAIS_AFTER });
    world.resource_mut::<Chronicle>().0.push(Event::CommanderMarked { player: target, by: side.id });
}

/// Calls that act after they are answered.
fn keep_promises(world: &mut World, lay: &Lay, side: &Side) {
    let Some(taken) = get::<Cause>(world, side.id).map(|c| c.taken.clone()) else { return };
    for (n, (call, left)) in taken.into_iter().enumerate() {
        match call {
            Call::Fleet if left == lay.tick => {
                let harbour = lay.posts.iter().find(|p| p.owner == side.id && p.kind == BuildingKind::Harbour);
                let quay = harbour.map(|h| Side { seat: Some(super::Seated { id: h.id, at: h.at }), ..*side });
                let Some(at) = quay.and_then(|q| door(world, &q)).or_else(|| door(world, side)) else { continue };
                for kind in [CompanyKind::Crossbows, CompanyKind::Knights] {
                    setup::raise_company(world, side.id, kind, usize::from(company_def(kind).men), at, 0);
                }
            }
            Call::Loan if left > 0 => {
                let Some(mut t) = get_mut::<Treasury>(world, side.id) else { continue };
                let back = LOAN_BACK.min(left as i32).min(t.0.get(Good::Gold));
                t.0.add(Good::Gold, -back);
                if let Some(mut c) = get_mut::<Cause>(world, side.id) {
                    c.taken[n].1 -= back as u64;
                }
            }
            _ => {}
        }
    }
}

/// Keep the strength of walls in step with masons at work and with the plan of
/// the castle.
fn shore_up(world: &mut World, side: &Side, tick: u64) {
    let Some(c) = get::<Cause>(world, side.id) else { return };
    let masons = c.under(Call::Masons, tick);
    let lately = c.taken.iter().any(|&(c, until)| c == Call::Masons && tick <= until + 2 * TICKS_PER_SECOND);
    let concentric = holds(world, side.id, Boon::ConcentricWalls);
    if !lately && !concentric {
        return;
    }
    use BuildingKind as B;
    for (b, mut h) in buildings_of(world, side.id) {
        let strong = matches!(b.kind, B::Tower | B::GreatTower | B::Camp);
        let wall = strong || matches!(b.kind, B::Wall | B::Palisade | B::Stair | B::Gatehouse);
        let mut max = hp_at(b.kind, b.level);
        if concentric && strong {
            max = max * 3 / 2;
        }
        if masons && wall {
            max = max * 13 / 10;
        }
        if max != h.max && wall {
            h.hp = (i64::from(h.hp) * i64::from(max) / i64::from(h.max.max(1))).max(1) as i32;
            h.max = max;
        }
    }
}

/// The Fida'is come for commanders who ride without guards.
fn strike(world: &mut World, lay: &Lay) {
    let mut marked: Vec<(u64, Entity, u64, Marked, Commander, V2, bool)> = world
        .query::<(&GameId, Entity, &Owner, &Marked, &Commander, &Body, Has<Housed>)>()
        .iter(world)
        .filter(|(_, _, _, m, ..)| lay.tick >= m.at)
        .map(|(id, e, o, m, c, b, housed)| (id.0, e, o.0, *m, *c, b.pos, housed))
        .collect();
    marked.sort_unstable_by_key(|m| m.0);
    for (_, e, owner, mark, him, at, housed) in marked {
        world.entity_mut(e).remove::<Marked>();
        let guarded = housed || lay.strength_near(lay.team(owner), at, GUARD_REACH) >= GUARDS;
        if him.fate != Fate::Free || guarded || lay.side(owner).is_none_or(|s| s.fallen) {
            continue;
        }
        let mut c = world.get_mut::<Commander>(e).expect("listed above");
        (c.fate, c.with, c.goal) = (Fate::Captive { until: lay.tick + CAPTIVITY }, 0, None);
        world.resource_mut::<Chronicle>().0.push(Event::CommanderDown { player: owner, by: mark.by });
    }
}

/// Captives whose time is up come home to the seat.
fn release(world: &mut World, lay: &Lay) {
    let mut freed: Vec<(u64, Entity, u64)> = world
        .query::<(&GameId, Entity, &Owner, &Commander)>()
        .iter(world)
        .filter(|(.., c)| matches!(c.fate, Fate::Captive { until } if lay.tick >= until))
        .map(|(id, e, o, _)| (id.0, e, o.0))
        .collect();
    freed.sort_unstable_by_key(|f| f.0);
    for (_, e, owner) in freed {
        let Some(at) = lay.side(owner).and_then(|s| door(world, s)) else { continue };
        *world.get_mut::<Commander>(e).expect("listed above") = Commander::default();
        if let Some(mut b) = world.get_mut::<Body>(e) {
            *b = Body::at(at, b.heading);
        }
        if let Some(mut h) = world.get_mut::<Health>(e) {
            h.hp = h.max;
        }
    }
}

/// The emirs' men ride for home when their time is up.
fn send_home(world: &mut World, tick: u64) {
    let mut leaving: Vec<(u64, u64)> = world
        .query::<(&GameId, &Guest, &Member)>()
        .iter(world)
        .filter(|(_, g, _)| tick >= g.until)
        .map(|(id, _, m)| (id.0, m.0))
        .collect();
    leaving.sort_unstable();
    let mut ranks: Vec<u64> = leaving.iter().map(|l| l.1).collect();
    ranks.sort_unstable();
    ranks.dedup();
    leaving.iter().for_each(|l| despawn(world, l.0));
    for id in ranks {
        close_ranks(world, id);
    }
}

/// What a lord would rather his enemies did not see.
type Secrets = Or<(With<Caravan>, With<Commander>)>;

/// Desert guides show their lord what his enemies would rather hide.
fn reveal(
    tick: Res<Tick>,
    mut vision: ResMut<Vision>,
    realms: Query<(&GameId, &Realm, &Cause)>,
    caravans: Query<(&Owner, &Body), Secrets>,
    camps: Query<(&Owner, &Building)>,
) {
    let mut guided: Vec<u8> = realms
        .iter()
        .filter(|(_, r, c)| r.fallen_at.is_none() && c.under(Call::Guides, tick.0))
        .map(|(_, r, _)| r.team)
        .collect();
    if guided.is_empty() {
        return;
    }
    guided.sort_unstable();
    guided.dedup();
    let team = |o: &Owner| realms.iter().find(|(id, ..)| id.0 == o.0).map(|(_, r, _)| r.team);
    let mut show = |o: &Owner, at: V2| {
        let Some(theirs) = team(o) else { return };
        for &ours in guided.iter().filter(|&&t| hostile(t, theirs)) {
            vision.0[usize::from(ours)].look(at, fx!("4"));
        }
    };
    caravans.iter().for_each(|(o, b)| show(o, b.pos));
    camps
        .iter()
        .filter(|(_, b)| b.kind == BuildingKind::Camp && b.standing())
        .for_each(|(o, b)| show(o, b.centre()));
}
