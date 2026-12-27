use super::ward::{Ward, stretches};
use super::*;
use saladin_sim::battle_line::{self, Plot, Station, battle_line};
use saladin_sim::companies::*;
use saladin_sim::{BuildState, BuildingKind, Domain, Fx, Goods, Layer, Order, Shape, Task, dist2, strength_of};

const MERGE_REACH: Fx = saladin_sim::fx!("12");
pub(crate) const HONOURS_AT: [u16; 3] = [20, 60, 140];
const YARD_QUEUE: usize = 5;
/// How long men who were told to run hear nothing else.
const RUNNING_BLIND: u64 = 8 * TICKS_PER_SECOND;
/// An order to hold no further off than this moves nobody.
const SAME_GROUND: Fx = saladin_sim::fx!("1");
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
            if laden(world, company) {
                return Err(Why::Laden);
            }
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

/// Whether anybody is inside this building or hull.
pub(crate) fn laden(world: &mut World, host: u64) -> bool {
    world.query::<&Housed>().iter(world).any(|h| h.host == host)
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

/// Let everybody out of a building or a hull: their ids in order. Those who were
/// indoors had no place in the ranks, so their companies number off afresh.
pub(crate) fn turn_out(world: &mut World, host: u64) -> Vec<u64> {
    let mut housed = world.query::<(&GameId, Entity, &Housed, Option<&Member>)>();
    let mut inside: Vec<(u64, Entity, u64)> = housed
        .iter(world)
        .filter(|(_, _, h, _)| h.host == host)
        .map(|(id, e, _, m)| (id.0, e, m.map_or(0, |m| m.0)))
        .collect();
    inside.sort_unstable_by_key(|i| i.0);
    let mut companies: Vec<u64> = inside.iter().map(|i| i.2).filter(|&c| c != 0).collect();
    companies.sort_unstable();
    companies.dedup();
    for (_, e, _) in &inside {
        world.entity_mut(*e).remove::<Housed>();
    }
    for company in companies {
        for (slot, (_, e)) in men_of(world, company).into_iter().enumerate() {
            if let Some(mut s) = world.get_mut::<Soldier>(e) {
                s.slot = slot as u8;
            }
        }
    }
    inside.into_iter().map(|i| i.0).collect()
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
    let intent = up_the_wall(world, player, *intent);
    let tick = world.resource::<Tick>().0;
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
    let middle = muster.iter().fold(V2::ZERO, |sum, m| sum.add(m.pos)).scale(Fx::ONE / muster.len().max(1) as i64);
    let at = map.halt(middle, at);
    let mut out = Vec::with_capacity(muster.len());
    let mut last = Why::NoWay;
    let line = battle_line(&muster, at, intent.facing, intent.width, intent.shape);
    let team = get::<Realm>(world, player).map_or(crate::works::NEUTRAL, |r| r.team);
    let settles = intent.subject == 0 && matches!(intent.task, Task::March | Task::Advance);
    let posted = if settles { posted(world, team, at, &muster) } else { Vec::new() };
    let mut ward = if intent.subject == 0 { Ward::round(world, team, at, &line) } else { None };
    if let Some(ward) = &mut ward {
        ward.settle(&posted);
    }
    let climbs = intent.task == Task::Occupy;
    let mut walls = if climbs { stretches(world, player, intent.subject, &muster) } else { Vec::new() };
    for mut s in line {
        if get::<Orders>(world, s.id)
            .is_some_and(|o| o.now.task == Task::Withdraw && tick < o.now.issued + RUNNING_BLIND)
        {
            last = Why::NotNow;
            continue;
        }
        let Some(m) = muster.iter().find(|m| m.id == s.id) else { continue };
        let domain = company_def(m.kind).domain;
        // Each company keeps its own place in the line where the ground allows,
        // and otherwise closes on the point that was clicked.
        let reach = |p: V2, r: i32| map.nearest_reachable(domain, m.pos, p, r);
        let refuge = (intent.task == Task::Withdraw).then(|| refuge(world, player, m.pos)).flatten();
        if domain == Domain::Land
            && let Some(ward) = &mut ward
        {
            s = ward.place(m, s, intent.shape);
        }
        let stretch = (0..walls.len()).min_by_key(|&n| (dist2(walls[n].centre(), s.at), n));
        if let Some(n) = stretch {
            s.at = walls.swap_remove(n).centre();
        }
        let own_place = if intent.subject != 0 && stretch.is_none() { None } else { reach(s.at, 3) };
        let Some(place) = refuge.and_then(|r| reach(r, 12)).or(own_place).or_else(|| reach(at, 12)) else {
            continue;
        };
        s.at = place;
        s.facing %= saladin_sim::formation::HEADINGS as u8;
        out.push((*m, s));
    }
    if ward.is_none() {
        make_room(world, &posted, intent.shape, &mut out);
    }
    if out.is_empty() { Err(last) } else { Ok(out) }
}

/// Tiles from where a line goes within which others may stand in its way.
const ABOUT: Fx = saladin_sim::fx!("40");

/// Companies of the same side that stand about `at` or were sent there before,
/// at their places.
fn posted(world: &World, team: u8, at: V2, but: &[battle_line::Muster]) -> Vec<(battle_line::Muster, Station, Shape)> {
    let Some(mut all) = world.try_query::<(&GameId, &Owner, &Company, &Orders, &Route)>() else { return Vec::new() };
    let mut out: Vec<_> = all
        .iter(world)
        .filter(|(id, owner, _, _, route)| {
            route.layer == Layer::Ground
                && but.iter().all(|m| m.id != id.0)
                && get::<Realm>(world, owner.0).is_some_and(|r| r.team == team)
        })
        .filter_map(|(id, _, company, orders, route)| {
            let last = orders.queue.last().unwrap_or(&orders.now);
            let stays = last.subject == 0 && matches!(last.task, Task::March | Task::Advance | Task::Hold);
            if !stays || dist2(last.at, at) > ABOUT * ABOUT {
                return None;
            }
            let men = men_of(world, id.0).len() as i32;
            let files = if last.files == 0 { battle_line::default_files(men) } else { last.files };
            let m = battle_line::Muster { id: id.0, kind: company.kind, men, pos: route.anchor };
            Some((m, Station { id: id.0, at: last.at, facing: last.facing, files }, last.shape))
        })
        .collect();
    out.sort_unstable_by_key(|p| p.0.id);
    out
}

/// Companies already posted keep their ground: whoever is sent there stands
/// beside them and not in their ranks.
fn make_room(world: &World, posted: &[(battle_line::Muster, Station, Shape)], shape: Shape, line: &mut [(battle_line::Muster, Station)]) {
    let map = world.resource::<Map>();
    let works = world.resource::<Works>();
    let domain = |m: &battle_line::Muster| company_def(m.kind).domain;
    let plots: Vec<(Domain, Plot)> =
        posted.iter().map(|(m, s, shape)| (domain(m), Plot::of(m.kind, m.men, *shape, s))).collect();
    for i in 0..line.len() {
        let (m, s) = line[i];
        let sort = domain(&m);
        let mut taken: Vec<Plot> = plots.iter().filter(|p| p.0 == sort).map(|p| p.1).collect();
        let here = Plot::of(m.kind, m.men, shape, &s);
        if !taken.iter().any(|t| t.meets(&here)) {
            continue;
        }
        let ours = line.iter().filter(|(o, _)| o.id != m.id && domain(o) == sort);
        taken.extend(ours.map(|(o, s)| Plot::of(o.kind, o.men, shape, s)));
        let open = |p: V2| {
            map.nearest_reachable(sort, m.pos, p, 0) == Some(p) && (sort == Domain::Sea || works.cell(Tile::under(p)).is_none())
        };
        line[i].1 = battle_line::beside(m.kind, m.men, shape, s, &taken, open);
    }
}

fn order(world: &mut World, player: u64, ids: Vec<u64>, intent: Intent, queued: bool) -> Result<(), Why> {
    let intent = up_the_wall(world, player, intent);
    let (muster, line): (Vec<_>, Vec<_>) = stations(world, player, ids, &intent)?.into_iter().unzip();
    let paces = battle_line::paces(&muster, &line);
    let tick = world.resource::<Tick>().0;
    let mut given = false;
    for (s, pace) in line.into_iter().zip(paces) {
        // Several companies sent at one wall each have a stretch of their own.
        let at_wall = get::<Building>(world, intent.subject).is_some_and(|b| b.kind == BuildingKind::Wall);
        let piece = (intent.task == Task::Occupy && at_wall)
            .then(|| world.resource::<Works>().cell(Tile::under(s.at)))
            .flatten()
            .filter(|c| c.kind == BuildingKind::Wall);
        let order = Order {
            task: intent.task,
            at: s.at,
            subject: if intent.subject == 0 { 0 } else { piece.map_or(intent.subject, |c| c.id) },
            facing: s.facing,
            files: s.files,
            shape: intent.shape,
            pace: if intent.task == Task::Withdraw { Fx::ZERO } else { pace },
            issued: tick,
        };
        // Set spears stay down only for men told to hold the ground and face they have.
        let stays = intent.task == Task::Hold
            && get::<Route>(world, s.id).is_some_and(|r| {
                dist2(r.anchor, order.at) <= SAME_GROUND * SAME_GROUND
                    && (intent.facing.is_none() || r.heading == order.facing)
            });
        if !get_mut::<Orders>(world, s.id).ok_or(Why::Gone)?.give(order, queued) {
            continue;
        }
        given = true;
        // A new order takes men out of the fight they are in, or into another.
        if !queued && let Some(mut contact) = get_mut::<Contact>(world, s.id) {
            *contact = Contact::default();
        }
        if let Some(mut d) = get_mut::<DrillState>(world, s.id)
            && !queued
            && d.drill == Drill::Brace
            && !stays
        {
            d.rise(tick);
        }
    }
    if given { Ok(()) } else { Err(Why::QueueFull) }
}

/// The nearest place of his own where a beaten man is safe.
pub(crate) fn refuge(world: &World, player: u64, from: V2) -> Option<V2> {
    let mut all = world.try_query::<(&GameId, &Owner, &Building)>()?;
    all.iter(world)
        .filter(|(_, o, b)| o.0 == player && b.standing() && b.def().store)
        .map(|(id, _, b)| (dist2(b.centre(), from), id.0, b.centre()))
        .min_by_key(|b| (b.0, b.1))
        .map(|b| b.2)
}

/// Nobody can stand inside a wall, so whoever is sent to his own goes up on it.
fn up_the_wall(world: &World, player: u64, intent: Intent) -> Intent {
    let team = get::<Realm>(world, player).map(|r| r.team);
    let wall = world.resource::<Works>().cell(Tile::under(intent.at)).filter(|c| {
        Some(c.team) == team
            && c.state == BuildState::Standing
            && matches!(c.kind, BuildingKind::Wall | BuildingKind::Stair)
    });
    match wall {
        Some(c) if intent.subject == 0 && matches!(intent.task, Task::March | Task::Occupy) => {
            Intent { task: Task::Occupy, subject: c.id, ..intent }
        }
        _ => intent,
    }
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
        let set = state.drill == Drill::Brace;
        state.drill = drill;
        state.until = match drill {
            Drill::None => if set { tick + DrillState::RISING } else { 0 },
            Drill::Brace => u64::MAX,
            Drill::Charge | Drill::Feign => tick + secs * TICKS_PER_SECOND,
        };
        if rest > 0 {
            state.ready_at = tick + rest * TICKS_PER_SECOND;
        }
        if drill == Drill::Brace {
            halt(world, id, tick)?;
        }
        given = true;
    }
    if given { Ok(()) } else { Err(last) }
}

/// Spears are set where the standard is now, toward the front last asked for.
fn halt(world: &mut World, id: u64, tick: u64) -> Result<(), Why> {
    let route = get::<Route>(world, id).ok_or(Why::Gone)?.clone();
    let now = get::<Orders>(world, id).ok_or(Why::Gone)?.now;
    if route.arrived && route.order == Some(now) {
        return Ok(());
    }
    let holds = now.task == Task::Hold && dist2(route.anchor, now.at) <= SAME_GROUND * SAME_GROUND;
    let facing = if holds { now.facing } else { route.heading };
    let order = Order { shape: now.shape, files: now.files, ..Order::stand(route.anchor, facing, tick) };
    *get_mut::<Orders>(world, id).ok_or(Why::Gone)? = Orders::stand(order);
    *get_mut::<Route>(world, id).ok_or(Why::Gone)? = Route {
        order: Some(order),
        heading: facing,
        points: Vec::new(),
        next: 0,
        arrived: true,
        short: false,
        ..route
    };
    Ok(())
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
    fresh.hired = old.hired;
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
        c.hired |= other.hired;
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
    // Men on loan are led beside a realm's own, not instead of them.
    let mut men = world.query_filtered::<(&Owner, &Soldier), Without<Guest>>();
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
    let halls = keeps
        .iter(world)
        .filter(|(o, b)| o.0 == player && b.kind == BuildingKind::Barracks && b.level > 1 && b.standing())
        .count() as i32;
    let mut sites = world.query::<(&Owner, &Site)>();
    let fiefs = sites.iter(world).filter(|(o, s)| {
        o.0 == player && s.kind == saladin_sim::SiteKind::Village && s.grant == Grant::Fief && s.linked
    });
    let cap = CAP_BASE + CAP_PER_TIER * (tier - 1) + halls.min(CAP_HALLS) + fiefs.count() as i32;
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
    if !building.standing() || !systems::may_raise(world, player, building.kind, kind) || def.side.is_some_and(|s| s != faction) {
        return Err(Why::WrongKind);
    }
    let mut raised = Err(Why::Nothing);
    for _ in 0..count {
        let paid = systems::price_now(world, player, kind);
        let (led, cap) = strength_led(world, player);
        raised = if led + strength_of(kind, i32::from(def.men)) > hire_cap(cap) {
            Err(Why::StrengthCap)
        } else if world.get::<Yard>(e).is_none_or(|y| y.queue.len() >= YARD_QUEUE) {
            Err(Why::QueueFull)
        } else {
            pay(world, player, &paid)
        };
        if raised.is_err() {
            break;
        }
        let done = systems::enlist(world, player, kind);
        if let Some(mut yard) = world.get_mut::<Yard>(e) {
            yard.queue.push(Muster { done, hired: led + def.weight > cap, ..Muster::new(kind, paid) });
        }
    }
    raised
}

fn levy(world: &mut World, player: u64, count: u8) -> Result<(), Why> {
    let kind = CompanyKind::Levy;
    let full = usize::from(company_def(kind).men);
    let men = usize::from(count).min(full);
    if men < COMPANY_MIN {
        return Err(Why::TooFew);
    }
    let keep = super::home_keep(world, player).map(|k| k.1.centre()).ok_or(Why::NotNow)?;
    let mut all = world.query::<(&GameId, &Owner, &Body, &Settler, Option<&Housed>)>();
    let mut near: Vec<(Fx, u64, V2, u64)> = all
        .iter(world)
        .filter(|(_, o, _, s, _)| o.0 == player && !matches!(s.errand, Errand::Afloat(_)))
        .map(|(id, _, b, _, inside)| (dist2(b.pos, keep), id.0, b.pos, inside.map_or(0, |h| h.host)))
        .collect();
    if near.len() < men {
        return Err(Why::TooFew);
    }
    let (led, cap) = strength_led(world, player);
    if led + strength_of(kind, men as i32) > hire_cap(cap) {
        return Err(Why::StrengthCap);
    }
    pay(world, player, &company_def(kind).price.share(men as i32, full as i32))?;
    near.sort_unstable_by_key(|n| (n.0, n.1));
    near.truncate(men);
    // Whoever was indoors steps out before the door.
    for (n, man) in near.iter_mut().enumerate().filter(|(_, man)| man.3 != 0) {
        let steps = doorsteps(world, player, man.3);
        if let Some(step) = steps.get(n % steps.len().clamp(1, DOORSTEPS)) {
            man.2 = step.centre();
        }
    }
    let id = setup::new_company(world, player, kind, men, near[0].2, 0);
    for (slot, (_, settler, pos, _)) in near.into_iter().enumerate() {
        despawn(world, settler);
        let soldier = Soldier::new(kind, slot as u8);
        spawn(world, (Owner(player), Member(id), soldier, Body::at(pos, 0), Health::full(company_def(kind).hp)));
    }
    Ok(())
}

/// Tiles beside a building that a crowd coming out of it fills.
const DOORSTEPS: usize = 6;

/// Open tiles beside a building, those toward the middle of the country first.
fn doorsteps(world: &World, player: u64, host: u64) -> Vec<Tile> {
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let team = get::<Realm>(world, player).map_or(crate::works::NEUTRAL, |r| r.team);
    let Some(b) = get::<Building>(world, host) else { return Vec::new() };
    let middle = Tile::new(map.size() / 2, map.size() / 2).centre();
    let mut out = saladin_sim::placement::border(b.kind, b.at, b.facing);
    out.retain(|&t| map.point_clear(Domain::Land, t.centre()) && works.may_stand(team, t, Layer::Ground, false));
    out.sort_unstable_by_key(|t| (dist2(t.centre(), middle), *t));
    out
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
    if get::<Passage>(world, host).is_some() {
        return Err(Why::NotNow);
    }
    let from = place_of_subject(world, host).ok_or(Why::Gone)?;
    let map = world.resource::<Map>().clone();
    if !laden(world, host) {
        return Err(Why::Nothing);
    }
    let landing = map
        .nearest_open(Domain::Land, to, 8)
        .filter(|p| dist2(*p, from) <= saladin_sim::fx!("36"))
        .ok_or(Why::TooFar)?;
    for id in turn_out(world, host) {
        let e = entity(world, id).ok_or(Why::Gone)?;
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
                *r = Route { anchor: landing, heading, ..Route::default() };
            }
        }
    }
    Ok(())
}
