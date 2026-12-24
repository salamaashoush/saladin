use super::*;
use saladin_sim::battle_line::{self, Station, battle_line};
use saladin_sim::companies::*;
use saladin_sim::{Domain, Fx, Goods, Order, Shape, Task, dist2, strength_of};

const MERGE_REACH: Fx = saladin_sim::fx!("12");
const HONOURS_AT: [u16; 3] = [20, 60, 140];
const YARD_QUEUE: usize = 5;
const STANDARD_PRICE: Goods = Goods::of(&[(Good::Gold, 60)]);

pub(super) fn carry_out(world: &mut World, player: u64, command: PlayerCommand) -> Result<(), Why> {
    use PlayerCommand as C;
    match command {
        C::Order { companies, intent, queued } => order(world, player, companies, intent, queued),
        C::Drill { companies, drill } => drill_all(world, player, companies, drill),
        C::Split { company, men } => {
            own_company(world, player, company)?;
            let ranks = men_of(world, company);
            if ranks.len() < usize::from(men) + COMPANY_MIN {
                return Err(Why::TooFew);
            }
            let rear = ranks[ranks.len() - usize::from(men)..].iter().map(|m| m.0).collect();
            part(world, player, company, rear)
        }
        C::Detach { men } => detach(world, player, men),
        C::Merge { into, from } => merge(world, player, into, from),
        C::Raise { at, kind, count } => raise(world, player, at, kind, count),
        C::CancelRaise { at, index } => {
            let e = own(world, player, at)?;
            let mut yard = world.get_mut::<Yard>(e).ok_or(Why::WrongKind)?;
            if usize::from(index) >= yard.queue.len() {
                return Err(Why::Gone);
            }
            let called_off = yard.queue.remove(usize::from(index));
            refund(world, player, &called_off.paid);
            Ok(())
        }
        C::Refill { companies, on } => {
            for id in own_companies(world, player, companies)? {
                get_mut::<Company>(world, id).ok_or(Why::Gone)?.refilling = on;
            }
            Ok(())
        }
        C::Disband { company } => {
            own_company(world, player, company)?;
            for (id, _) in men_of(world, company) {
                despawn(world, id);
            }
            despawn(world, company);
            Ok(())
        }
        C::Honour { company, trait_ } => {
            own_company(world, player, company)?;
            let mut c = get_mut::<Company>(world, company).ok_or(Why::Gone)?;
            if c.honours == 0 || c.trait_.is_some() {
                return Err(Why::Nothing);
            }
            c.trait_ = Some(trait_);
            Ok(())
        }
        C::Attach { company, standard } => {
            own_company(world, player, company)?;
            if get::<Company>(world, company).is_some_and(|c| c.standard == standard) {
                return Err(Why::Nothing);
            }
            if standard != Standard::None {
                has_standing(world, player, BuildingKind::Shrine)?;
                pay(world, player, &STANDARD_PRICE)?;
            }
            get_mut::<Company>(world, company).ok_or(Why::Gone)?.standard = standard;
            Ok(())
        }
        C::Ride { with, to } => {
            if with != 0 {
                own_company(world, player, with)?;
            }
            let goal = to.and_then(|p| world.resource::<Map>().nearest_open(Domain::Land, p, 12));
            let mut all = world.query::<(&Owner, &mut Commander)>();
            let (_, mut him) = all.iter_mut(world).find(|(o, _)| o.0 == player).ok_or(Why::Gone)?;
            if him.fate != Fate::Free {
                return Err(Why::NotNow);
            }
            (him.with, him.goal) = (with, goal);
            Ok(())
        }
        C::Levy { count } => levy(world, player, count),
        C::Dismiss { company } => dismiss(world, player, company),
        C::Unload { host, to } => unload(world, player, host, to),
        _ => Err(Why::WrongKind),
    }
}

/// Men of a company in rank order: id and entity.
pub fn men_of(world: &World, company: u64) -> Vec<(u64, Entity)> {
    let Some(men) = get::<Men>(world, company) else { return Vec::new() };
    let mut out: Vec<(u8, u64, Entity)> = men
        .iter()
        .filter_map(|e| Some((world.get::<Soldier>(e)?.slot, world.get::<GameId>(e)?.0, e)))
        .collect();
    out.sort_unstable_by_key(|m| (m.0, m.1));
    out.into_iter().map(|(_, id, e)| (id, e)).collect()
}

fn own_company(world: &World, player: u64, id: u64) -> Result<Entity, Why> {
    let e = own(world, player, id)?;
    if world.get::<Company>(e).is_none() {
        return Err(Why::WrongKind);
    }
    if world.get::<Nerve>(e).is_some_and(|n| n.broken) {
        return Err(Why::Broken);
    }
    Ok(e)
}

/// The player's own among `ids`, each once, in id order. Losing a company
/// between the click and the tick must not void the order for the rest.
fn own_companies(world: &World, player: u64, mut ids: Vec<u64>) -> Result<Vec<u64>, Why> {
    ids.sort_unstable();
    ids.dedup();
    let mut last = Why::Nothing;
    ids.retain(|&id| own_company(world, player, id).map_err(|why| last = why).is_ok());
    if ids.is_empty() { Err(last) } else { Ok(ids) }
}

/// Where an intent would put every one of these companies, in the order they
/// are told. The ghost under the cursor asks this and the order obeys it, so
/// what a player is shown is what he gets.
pub fn stations(world: &World, player: u64, ids: Vec<u64>, intent: &Intent) -> Result<Vec<(battle_line::Muster, Station)>, Why> {
    let ids = own_companies(world, player, ids)?;
    let map = world.resource::<Map>();
    let mut at = intent.at;
    if intent.subject != 0 {
        at = place_of_subject(world, intent.subject).ok_or(Why::Gone)?;
    } else if matches!(intent.task, Task::Attack | Task::Guard | Task::Occupy) {
        return Err(Why::Nothing);
    }
    if intent.width < Fx::ZERO || !map.contains(Tile::under(at)) {
        return Err(Why::NoWay);
    }
    let muster: Vec<battle_line::Muster> = ids
        .iter()
        .filter_map(|&id| {
            Some(battle_line::Muster {
                id,
                kind: get::<Company>(world, id)?.kind,
                men: men_of(world, id).len() as i32,
                pos: get::<Route>(world, id)?.anchor,
            })
        })
        .collect();
    let mut out = Vec::with_capacity(muster.len());
    for mut s in battle_line(&muster, at, intent.facing, intent.width, intent.shape) {
        let Some(m) = muster.iter().find(|m| m.id == s.id) else { continue };
        let domain = company_def(m.kind).domain;
        // Each company keeps its own place in the line where the ground allows,
        // and otherwise closes on the point that was clicked.
        let reach = |p: V2, r: i32| map.nearest_open(domain, p, r).filter(|&p| map.connected(domain, m.pos, p));
        let in_line = if intent.subject != 0 { None } else { reach(s.at, 3) };
        let Some(place) = in_line.or_else(|| reach(at, 12)) else { continue };
        s.at = place;
        s.facing %= saladin_sim::formation::HEADINGS as u8;
        out.push((*m, s));
    }
    if out.is_empty() { Err(Why::NoWay) } else { Ok(out) }
}

fn order(world: &mut World, player: u64, ids: Vec<u64>, intent: Intent, queued: bool) -> Result<(), Why> {
    let places = stations(world, player, ids, &intent)?;
    let issued = world.resource::<Tick>().0;
    let slowest = places.iter().map(|(m, _)| company_def(m.kind).speed).min().unwrap_or(Fx::ZERO);
    let pace = if intent.task == Task::Withdraw { Fx::ZERO } else { slowest };
    let mut given = false;
    for (_, s) in places {
        let order = Order {
            task: intent.task,
            at: s.at,
            subject: intent.subject,
            facing: s.facing,
            files: s.files,
            shape: intent.shape,
            pace,
            issued,
        };
        given |= get_mut::<Orders>(world, s.id).ok_or(Why::Gone)?.give(order, queued);
    }
    if given { Ok(()) } else { Err(Why::QueueFull) }
}

/// Where something one may attack, guard or enter now stands.
pub fn place_of_subject(world: &World, id: u64) -> Option<V2> {
    let e = entity(world, id)?;
    if let Some(r) = world.get::<Route>(e) {
        return Some(r.anchor);
    }
    if let Some(b) = world.get::<Building>(e) {
        return Some(b.centre());
    }
    if let Some(s) = world.get::<Site>(e) {
        return Some(s.at.centre());
    }
    world.get::<Body>(e).map(|b| b.pos)
}

fn drill_all(world: &mut World, player: u64, ids: Vec<u64>, drill: Drill) -> Result<(), Why> {
    let tick = world.resource::<Tick>().0;
    let mut given = false;
    let mut last = Why::WrongKind;
    for id in own_companies(world, player, ids)? {
        let def = company_def(get::<Company>(world, id).ok_or(Why::Gone)?.kind);
        let shape = get::<Orders>(world, id).ok_or(Why::Gone)?.now.shape;
        let able = match drill {
            Drill::None => true,
            Drill::Brace => def.role == Role::Foot,
            Drill::Charge => def.charge > Fx::ONE || (def.role == Role::Foot && shape == Shape::Wedge),
            Drill::Feign => def.role == Role::Horse && def.side == Some(saladin_sim::Faction::Ayyubid),
        };
        if !able {
            continue;
        }
        let mut state = get_mut::<DrillState>(world, id).ok_or(Why::Gone)?;
        if drill != Drill::None && tick < state.ready_at {
            last = Why::NotNow;
            continue;
        }
        let (secs, rest) = match drill {
            Drill::None | Drill::Brace => (0, 0),
            Drill::Charge => (5, 25),
            Drill::Feign => (6, 25),
        };
        state.drill = drill;
        state.until = if secs == 0 { u64::MAX } else { tick + secs * TICKS_PER_SECOND };
        if rest > 0 {
            state.ready_at = tick + rest * TICKS_PER_SECOND;
        }
        given = true;
    }
    if given { Ok(()) } else { Err(last) }
}

fn detach(world: &mut World, player: u64, mut men: Vec<u64>) -> Result<(), Why> {
    men.sort_unstable();
    men.dedup();
    let company = men.iter().find_map(|&m| get::<Member>(world, m)).ok_or(Why::Gone)?.0;
    own_company(world, player, company)?;
    let ranks = men_of(world, company);
    let picked: Vec<u64> = ranks.iter().map(|m| m.0).filter(|id| men.binary_search(id).is_ok()).collect();
    if picked.len() != men.len() {
        return Err(Why::WrongKind);
    }
    if picked.len() < COMPANY_MIN || ranks.len() - picked.len() < COMPANY_MIN {
        return Err(Why::TooFew);
    }
    part(world, player, company, picked)
}

/// Move `leaving` into a new company with the same orders. The record stays with
/// the larger part.
fn part(world: &mut World, player: u64, company: u64, leaving: Vec<u64>) -> Result<(), Why> {
    if leaving.len() < COMPANY_MIN {
        return Err(Why::TooFew);
    }
    let e = own_company(world, player, company)?;
    let old = world.get::<Company>(e).ok_or(Why::Gone)?.clone();
    let orders = world.get::<Orders>(e).ok_or(Why::Gone)?.clone();
    let (nerve, supply) = (*world.get::<Nerve>(e).ok_or(Why::Gone)?, *world.get::<Supply>(e).ok_or(Why::Gone)?);
    let heading = world.get::<Route>(e).ok_or(Why::Gone)?.heading;
    let staying = men_of(world, company).len() - leaving.len();
    let at = centre_of(world, &leaving).ok_or(Why::Gone)?;
    let at = world.resource::<Map>().nearest_open(company_def(old.kind).domain, at, 12).unwrap_or(at);

    let id = setup::new_company(world, player, old.kind, leaving.len(), at, heading);
    let share = |n: usize| (usize::from(old.size) * n / (staying + leaving.len())) as u8;
    let mut fresh = get_mut::<Company>(world, id).ok_or(Why::Gone)?;
    fresh.size = share(leaving.len());
    let to_new = leaving.len() > staying;
    if to_new {
        (fresh.honours, fresh.trait_, fresh.kills, fresh.standard) = (old.honours, old.trait_, old.kills, old.standard);
    }
    let mut parent = get_mut::<Company>(world, company).ok_or(Why::Gone)?;
    parent.size -= share(leaving.len());
    if to_new {
        (parent.honours, parent.trait_, parent.kills, parent.standard) = (0, None, 0, Standard::None);
    }
    let new = entity(world, id).ok_or(Why::Gone)?;
    world.entity_mut(new).insert((nerve, supply));
    // A company that was marching marches on; one that stood stays where its men are.
    if orders.now.task != Task::Hold {
        world.entity_mut(new).insert(orders);
    }
    for man in leaving {
        let e = entity(world, man).ok_or(Why::Gone)?;
        world.entity_mut(e).insert(Member(id));
    }
    dress(world, company);
    dress(world, id);
    Ok(())
}

fn merge(world: &mut World, player: u64, into: u64, from: Vec<u64>) -> Result<(), Why> {
    own_company(world, player, into)?;
    let kind = get::<Company>(world, into).ok_or(Why::Gone)?.kind;
    let home = get::<Route>(world, into).ok_or(Why::Gone)?.anchor;
    let mut from = own_companies(world, player, from)?;
    from.retain(|&id| id != into);
    if from.is_empty() {
        return Err(Why::Nothing);
    }
    let mut total = men_of(world, into).len();
    for &id in &from {
        if get::<Company>(world, id).is_none_or(|c| c.kind != kind) {
            return Err(Why::WrongKind);
        }
        if get::<Route>(world, id).is_none_or(|r| dist2(r.anchor, home) > MERGE_REACH * MERGE_REACH) {
            return Err(Why::TooFar);
        }
        total += men_of(world, id).len();
    }
    if total > COMPANY_MAX {
        return Err(Why::TooMany);
    }
    for id in from {
        let joining = men_of(world, id);
        let (ours, theirs) = (men_of(world, into).len() as i64, joining.len() as i64);
        let other = get::<Company>(world, id).ok_or(Why::Gone)?.clone();
        let theirs_nerve = *get::<Nerve>(world, id).ok_or(Why::Gone)?;
        let theirs_supply = *get::<Supply>(world, id).ok_or(Why::Gone)?;
        // The weighted mean, so joining a steady company cannot launder fear.
        let blend = |a: Fx, b: Fx| (a * ours + b * theirs) / (ours + theirs).max(1);
        let mut nerve = get_mut::<Nerve>(world, into).ok_or(Why::Gone)?;
        nerve.now = blend(nerve.now, theirs_nerve.now);
        nerve.breaks = nerve.breaks.max(theirs_nerve.breaks);
        let mut supply = get_mut::<Supply>(world, into).ok_or(Why::Gone)?;
        supply.thirst = blend(supply.thirst, theirs_supply.thirst);
        supply.fed = blend(supply.fed, theirs_supply.fed);
        let mut c = get_mut::<Company>(world, into).ok_or(Why::Gone)?;
        c.size = (usize::from(c.size) + usize::from(other.size)).min(COMPANY_MAX) as u8;
        c.kills = c.kills.max(other.kills);
        c.honours = HONOURS_AT.iter().filter(|&&n| c.kills >= n).count() as u8;
        let base = men_of(world, into).len() as u8;
        for (n, (_, e)) in joining.into_iter().enumerate() {
            world.get_mut::<Soldier>(e).ok_or(Why::Gone)?.slot = base + n as u8;
            world.entity_mut(e).insert(Member(into));
        }
        despawn(world, id);
    }
    dress(world, into);
    Ok(())
}

/// Close the ranks: slots run from zero without gaps.
pub(crate) fn dress(world: &mut World, company: u64) {
    for (n, (_, e)) in men_of(world, company).into_iter().enumerate() {
        if let Some(mut s) = world.get_mut::<Soldier>(e) {
            s.slot = n as u8;
        }
    }
}

fn centre_of(world: &World, men: &[u64]) -> Option<V2> {
    let at: Vec<V2> = men.iter().filter_map(|&m| get::<Body>(world, m)).map(|b| b.pos).collect();
    let sum = at.iter().fold(V2::ZERO, |a, p| a.add(*p));
    let n = Fx::from_num(at.len() as i32);
    (!at.is_empty()).then(|| V2::new(sum.x / n, sum.y / n))
}

/// Strength a realm leads or has in training, and the most it may.
pub fn strength_led(world: &mut World, player: u64) -> (Fx, Fx) {
    let mut men = world.query::<(&Owner, &Soldier)>();
    let field: Fx = men.iter(world).filter(|(o, _)| o.0 == player).map(|(_, s)| strength_of(s.kind, 1)).sum();
    let mut yards = world.query::<(&Owner, &Yard)>();
    let raising: Fx = yards
        .iter(world)
        .filter(|(o, _)| o.0 == player)
        .flat_map(|(_, y)| &y.queue)
        .map(|m| strength_of(m.kind, i32::from(company_def(m.kind).men) - i32::from(m.out)))
        .sum();
    let mut keeps = world.query::<(&Owner, &Building)>();
    let tier = keeps
        .iter(world)
        .filter(|(o, b)| o.0 == player && b.kind == BuildingKind::Keep && b.standing())
        .map(|(_, b)| i32::from(b.level))
        .max()
        .unwrap_or(1);
    let mut sites = world.query::<(&Owner, &Site)>();
    let fiefs = sites.iter(world).filter(|(o, s)| {
        o.0 == player && s.kind == saladin_sim::SiteKind::Village && s.grant == Grant::Fief && s.linked
    });
    let cap = CAP_BASE + CAP_PER_TIER * (tier - 1) + fiefs.count() as i32;
    (field + raising, Fx::from_num(cap.min(CAP_MAX)))
}

fn has_standing(world: &mut World, player: u64, kind: BuildingKind) -> Result<(), Why> {
    let mut all = world.query::<(&Owner, &Building)>();
    let has = all.iter(world).any(|(o, b)| o.0 == player && b.kind == kind && b.standing());
    if has { Ok(()) } else { Err(Why::Place(Fault::Requires(kind))) }
}

fn raise(world: &mut World, player: u64, at: u64, kind: CompanyKind, count: u8) -> Result<(), Why> {
    let e = own(world, player, at)?;
    let building = *world.get::<Building>(e).ok_or(Why::WrongKind)?;
    let def = company_def(kind);
    let faction = get::<Realm>(world, player).ok_or(Why::Gone)?.faction;
    if !building.standing() || !building.def().raises.contains(&kind) || def.side.is_some_and(|s| s != faction) {
        return Err(Why::WrongKind);
    }
    let mut raised = Err(Why::Nothing);
    for _ in 0..count {
        let (led, cap) = strength_led(world, player);
        raised = if led + strength_of(kind, i32::from(def.men)) > cap {
            Err(Why::StrengthCap)
        } else if world.get::<Yard>(e).is_none_or(|y| y.queue.len() >= YARD_QUEUE) {
            Err(Why::QueueFull)
        } else {
            pay(world, player, &def.price)
        };
        if raised.is_err() {
            break;
        }
        if let Some(mut yard) = world.get_mut::<Yard>(e) {
            yard.queue.push(Muster::new(kind, def.price));
        }
    }
    raised
}

fn keep_of(world: &mut World, player: u64) -> Option<V2> {
    let mut all = world.query::<(&GameId, &Owner, &Building)>();
    all.iter(world)
        .filter(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep && b.standing())
        .min_by_key(|(id, _, _)| id.0)
        .map(|(_, _, b)| b.centre())
}

fn levy(world: &mut World, player: u64, count: u8) -> Result<(), Why> {
    let kind = CompanyKind::Levy;
    let full = usize::from(company_def(kind).men);
    let men = usize::from(count).min(full);
    if men < COMPANY_MIN {
        return Err(Why::TooFew);
    }
    let keep = keep_of(world, player).ok_or(Why::NotNow)?;
    let mut all = world.query::<(&GameId, &Owner, &Body, &Settler)>();
    let mut near: Vec<(Fx, u64, V2)> = all
        .iter(world)
        .filter(|(_, o, ..)| o.0 == player)
        .map(|(id, _, b, _)| (dist2(b.pos, keep), id.0, b.pos))
        .collect();
    if near.len() < men {
        return Err(Why::TooFew);
    }
    let (led, cap) = strength_led(world, player);
    if led + strength_of(kind, men as i32) > cap {
        return Err(Why::StrengthCap);
    }
    pay(world, player, &company_def(kind).price.share(men as i32, full as i32))?;
    near.sort_unstable_by_key(|n| (n.0, n.1));
    near.truncate(men);
    let id = setup::new_company(world, player, kind, men, near[0].2, 0);
    for (slot, (_, settler, pos)) in near.into_iter().enumerate() {
        despawn(world, settler);
        let soldier = Soldier { kind, slot: slot as u8, cooldown: 0, target: 0 };
        spawn(world, (Owner(player), Member(id), soldier, Body::at(pos, 0), Health::full(company_def(kind).hp)));
    }
    Ok(())
}

fn dismiss(world: &mut World, player: u64, company: u64) -> Result<(), Why> {
    own_company(world, player, company)?;
    if get::<Company>(world, company).is_none_or(|c| c.kind != CompanyKind::Levy) {
        return Err(Why::WrongKind);
    }
    for (id, e) in men_of(world, company) {
        let at = world.get::<Body>(e).map(|b| b.pos);
        despawn(world, id);
        if let Some(at) = at {
            setup::spawn_settler(world, player, at);
        }
    }
    despawn(world, company);
    Ok(())
}

fn unload(world: &mut World, player: u64, host: u64, to: V2) -> Result<(), Why> {
    own(world, player, host)?;
    let from = place_of_subject(world, host).ok_or(Why::Gone)?;
    let map = world.resource::<Map>().clone();
    let mut housed = world.query::<(&GameId, &Housed)>();
    let mut inside: Vec<u64> = housed.iter(world).filter(|(_, h)| h.host == host).map(|(id, _)| id.0).collect();
    inside.sort_unstable();
    if inside.is_empty() {
        return Err(Why::Nothing);
    }
    let landing = map
        .nearest_open(Domain::Land, to, 8)
        .filter(|p| dist2(*p, from) <= saladin_sim::fx!("36"))
        .ok_or(Why::TooFar)?;
    for id in inside {
        let e = entity(world, id).ok_or(Why::Gone)?;
        world.entity_mut(e).remove::<Housed>();
        if let Some(mut b) = world.get_mut::<Body>(e) {
            b.pos = landing;
        }
        // The company forms where it lands, not where it went in.
        if let Some(Member(company)) = world.get::<Member>(e).copied() {
            let tick = world.resource::<Tick>().0;
            let c = entity(world, company).ok_or(Why::Gone)?;
            let heading = world.get::<Route>(c).map_or(0, |r| r.heading);
            world.entity_mut(c).insert(Orders::stand(Order::stand(landing, heading, tick)));
            if let Some(mut r) = world.get_mut::<Route>(c) {
                r.anchor = landing;
            }
        }
    }
    Ok(())
}
