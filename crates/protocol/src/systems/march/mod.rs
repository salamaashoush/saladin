//! One way per company. Its standard walks it and every man keeps his place in
//! ranks that follow, so a click is answered on the tick that applies it.

mod lanes;
mod leaders;
mod ranks;
mod way;

pub use way::path_between;
pub(super) use way::{Joints, Paths};

use super::roster::{Band, Man, Roster};
use crate::commands::{place_of_subject, refuge};
use crate::*;
use ranks::{Gait, Goal};
use saladin_sim::battle_line::default_files;
use saladin_sim::formation::{HEADINGS, heading_dir, heading_of, places};
use saladin_sim::steer::turn;
use saladin_sim::{
    BuildState, BuildingKind, CompanyKind, Domain, Drill, Fx, Layer, Order, Role, Shape, Spot, Task, Tile, company_def,
    Ground, dist, dist2, fx,
};
use way::Lie;

const TICK: Fx = fx!("0.05");
/// Tiles one search may look at, and all searches of a tick together. A company
/// left over sets off by eye and finds its way on the next tick.
const ROUTE_BUDGET: usize = 24_000;
const TICK_BUDGET: usize = 5_000;
const CHASE_BUDGET: usize = 2_000;
/// How far off a comrade's way may lie, or end, and still be taken.
const SHARED: Fx = fx!("16");
const LONG_WAY: Fx = fx!("50");
/// Something followed must stray this far before the way is laid again.
const STRAY: Fx = fx!("1.5");
/// Ticks between two looks for a way that was not there, and for one up a wall
/// where a ladder or a heap of stones has shown itself.
const LOOK_AGAIN: u64 = 100;
const LOOK_UP: u64 = 20;
/// How far along the wall from the piece they were sent to men look for a way up.
const LADDERS: i32 = 3;
/// How far behind its standard a company's last rank stands.
const DEPTH: Fx = places(2, 1);
/// So far short of its place a company begins to wheel into line.
const WHEEL: Fx = fx!("2.5");
/// How far a feigned flight goes.
const FEIGN: i32 = 12;

pub(super) fn forget(world: &mut World) {
    world.insert_resource(Paths::default());
    world.insert_resource(Joints::default());
}

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((march, leaders::lead, leaders::carry).chain().in_set(SimSet::March));
}

/// What the systems of a march keep between ticks to spare the allocator.
#[derive(Default)]
struct Scratch {
    roster: Roster,
    goals: Vec<Goal>,
    ranks: ranks::Dressing,
    spent: usize,
}

/// Whether a ship was sent against another by name: she rows at her, ram first,
/// and lies alongside. Whoever only meets one stands off and shoots.
fn closes_in(world: &World, kind: CompanyKind, order: &Order) -> bool {
    let hull = |k: CompanyKind| company_def(k).role == Role::Hull;
    order.task == Task::Attack && hull(kind) && get::<Company>(world, order.subject).is_some_and(|c| hull(c.kind))
}

fn march(world: &mut World, mut scratch: Local<Scratch>) {
    let s = &mut *scratch;
    world.init_resource::<Paths>();
    world.init_resource::<Joints>();
    let map = world.resource::<Map>().clone();
    world.resource_scope(|world, mut j: Mut<Joints>| j.keep_up(&map, world.resource::<Works>()));
    s.roster.call(world);
    s.goals.clear();
    s.goals.resize(s.roster.men.len(), Goal::default());
    s.spent = 0;
    for n in 0..s.roster.bands.len() {
        let band = s.roster.bands[n];
        lead_band(world, &map, &band, s);
    }
    ranks::step(world, &map, s);
}

/// How a company stands at the start of a tick.
#[derive(Clone, Copy)]
struct Affairs {
    orders: Order,
    nerve: Nerve,
    drill: DrillState,
    contact: Contact,
    supply: Supply,
    /// Bows or engines sent against a building: they stay at that.
    bombards: bool,
    /// A ship that rows at another to ram and board her.
    closes: bool,
}

impl Affairs {
    fn of(world: &World, company: Entity) -> Option<Affairs> {
        let orders = world.get::<Orders>(company)?.now;
        let kind = world.get::<Company>(company)?.kind;
        let role = company_def(kind).role;
        Some(Affairs {
            orders,
            closes: closes_in(world, kind, &orders),
            bombards: orders.task == Task::Attack
                && matches!(role, Role::Missile | Role::Engine)
                && get::<Building>(world, orders.subject).is_some(),
            nerve: *world.get::<Nerve>(company)?,
            drill: *world.get::<DrillState>(company)?,
            contact: *world.get::<Contact>(company)?,
            supply: *world.get::<Supply>(company)?,
        })
    }

    /// Whether the company goes to meet its foe rather than let him come.
    fn meets(&self) -> bool {
        self.contact.foe != 0
            && !self.nerve.broken
            && !self.bombards
            && !matches!(self.orders.task, Task::Hold | Task::Occupy | Task::Withdraw)
    }
}

/// Decide what a company is about, move its standard and give every man a goal.
fn lead_band(world: &mut World, map: &Map, band: &Band, s: &mut Scratch) {
    let tick = world.resource::<Tick>().0;
    follow_subject(world, band, tick);
    let e = band.entity;
    let Some(mut now) = Affairs::of(world, e) else { return };
    let Some(mut route) = world.get_mut::<Route>(e).map(|mut r| std::mem::take(r.bypass_change_detection())) else {
        return;
    };
    let before = (route.anchor, route.heading, route.arrived, route.files, route.next, route.order, route.short);

    if now.drill.drill != Drill::None && tick >= now.drill.until {
        // A feigned flight ends facing the pursuer with a charge in hand.
        let ready_at = if now.drill.drill == Drill::Feign { tick } else { now.drill.ready_at };
        now.drill = DrillState { drill: Drill::None, until: 0, ready_at };
        *world.get_mut::<DrillState>(e).expect("read above") = now.drill;
    }

    let gait = Gait::of(band.kind, &now, route.layer, tick);
    let will = will_of(world, map, band, &now, &route);
    let new_way = route.order.is_none_or(|o| !same_business(&o, &will));
    // Something was built where the standard stands: they draw up beside it.
    let ousted = route.arrived && (tick + band.id).is_multiple_of(LOOK_AGAIN) && {
        let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
        !lie.open(Tile::under(route.anchor), route.layer)
    };
    if gait.halted && !gait.rooted {
        // A line locked in a fight wheels slowly, so a blow from the side stays one.
        if tick.is_multiple_of(4) {
            route.heading = turn(route.heading, will.facing, 1);
        }
    } else if !gait.rooted && (new_way || ousted || route.short && looks_again(world, band, &will, tick)) {
        let mut paths = std::mem::take(&mut *world.resource_mut::<Paths>());
        lay(world, map, band, s, &mut paths, &mut route, &will);
        world.insert_resource(paths);
        if new_way && route.short && will.subject == 0 && route.order == Some(now.orders) {
            world.resource_mut::<Chronicle>().0.push(Event::NoWay { company: band.id });
        }
    }
    let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
    if !gait.rooted && !gait.halted {
        let gait = if !gait.runs && now.contact.foe == 0 && lanes::gives_way(world, band, &route, gait.speed, &s.roster) {
            Gait { speed: gait.speed / 4, ..gait }
        } else {
            gait
        };
        advance(world, &lie, band, &mut route, &will, gait, &s.roster.men[band.men()]);
    }
    let halt = route.arrived && !before.2;
    ranks::form(world, &lie, band, &mut route, (&will, gait), halt, s);

    let done = route.arrived && !route.short && now.contact.foe == 0 && route.order.is_some_and(|o| same_business(&o, &now.orders));
    let after = (route.anchor, route.heading, route.arrived, route.files, route.next, route.order, route.short);
    let mut r = world.get_mut::<Route>(e).expect("taken above");
    *r.bypass_change_detection() = route;
    if before != after {
        r.set_changed();
    }
    if done {
        next_order(world, e, tick);
    }
}

/// Orders that need no new way. What moves is followed with some slack.
fn same_business(a: &Order, b: &Order) -> bool {
    let slack = if b.subject != 0 { STRAY } else { Fx::ZERO };
    dist2(a.at, b.at) <= slack * slack && Order { at: b.at, facing: b.facing, ..*a } == *b
        && (a.facing == b.facing || b.subject != 0)
}

/// Keep an order about a moving thing pointed at where it was last seen, and
/// give it up when the thing is no more.
fn follow_subject(world: &mut World, band: &Band, tick: u64) {
    let Some(o) = world.get::<Orders>(band.entity) else { return };
    let now = o.now;
    if now.subject == 0 {
        return;
    }
    let at = place_of_subject(world, now.subject);
    let anchor = world.get::<Route>(band.entity).map_or(band.middle, |r| r.anchor);
    let seen = at.is_some_and(|at| {
        let own = get::<Owner>(world, now.subject)
            .and_then(|o| get::<Realm>(world, o.0))
            .is_some_and(|r| r.team == band.team);
        own || get::<Building>(world, now.subject).is_some() || world.resource::<Vision>().sees(band.team, at)
    });
    let mut orders = world.get_mut::<Orders>(band.entity).expect("read above");
    match at {
        Some(at) if seen && dist2(at, now.at) > STRAY * STRAY => orders.now.at = at,
        Some(_) => {}
        None if orders.queue.is_empty() => {
            orders.now = Order { shape: now.shape, files: now.files, ..Order::stand(anchor, now.facing, tick) };
        }
        None => {
            let next = orders.queue.remove(0);
            orders.now = Order { issued: tick, ..next };
        }
    }
}

/// What the company really does now: its orders, unless fear, a feint or an
/// enemy at hand comes first.
fn will_of(world: &World, map: &Map, band: &Band, now: &Affairs, route: &Route) -> Order {
    let Affairs { orders, nerve, drill, contact, .. } = now;
    let flight = |at: V2, mark: u64| Order {
        task: Task::Withdraw,
        at,
        subject: 0,
        facing: heading_of(at.sub(band.middle)),
        files: 0,
        shape: Shape::Line,
        pace: Fx::ZERO,
        issued: mark,
    };
    let already = |mark: u64| route.order.filter(|o| o.task == Task::Withdraw && o.issued == mark);
    if nerve.broken {
        return already(nerve.broke_at).unwrap_or_else(|| {
            flight(refuge(world, band.owner, band.middle).unwrap_or(orders.at), nerve.broke_at)
        });
    }
    if drill.drill == Drill::Feign {
        return already(drill.until).unwrap_or_else(|| {
            let from = if contact.foe != 0 { contact.at } else { band.middle.add(heading_dir(route.heading)) };
            let away = saladin_sim::steer::unit(band.middle.sub(from));
            let goal = (4..=FEIGN)
                .rev()
                .map(|n| band.middle.add(away.scale(Fx::from_num(n))))
                .find(|&p| map.connected(Domain::Land, band.middle, p) && map.point_clear(Domain::Land, p));
            flight(goal.unwrap_or(band.middle), drill.until)
        });
    }
    if now.meets() {
        let facing = heading_of(contact.at.sub(band.middle));
        return Order { task: Task::Attack, at: contact.at, subject: contact.foe, facing, pace: Fx::ZERO, ..*orders };
    }
    *orders
}

/// Lay the way to an order's place, setting off from amid the men.
fn lay(world: &World, map: &Map, band: &Band, s: &mut Scratch, paths: &mut Paths, route: &mut Route, order: &Order) {
    let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
    let men = &s.roster.men[band.men()];
    let front = way::vanguard(men, band.middle);
    let in_ranks = route.order.is_some() && dist2(route.anchor, band.middle) < fx!("9") && route.layer == front.layer;
    let free = lie.open(Tile::under(route.anchor), route.layer);
    let from = if order.subject != 0 && in_ranks && free && order.task == Task::Attack {
        Spot { at: route.anchor, layer: route.layer }
    } else {
        way::foothold(&lie, band.middle, front)
    };
    let layer = level_of(world, band, order, front.layer);
    let mut goal = Spot { at: order.at, layer };
    if order.task == Task::Guard {
        let look = get::<Route>(world, order.subject).map_or(order.facing, |r| r.heading);
        goal.at = goal.at.sub(heading_dir(look).scale(fx!("3")));
    }
    let near = way::beside(&lie, goal, from.at);
    let Some(goal) = near.or_else(|| way::beside(&lie, Spot { at: order.at, ..goal }, from.at)) else {
        *route = Route {
            order: Some(*order),
            anchor: from.at,
            layer: from.layer,
            heading: route.heading,
            files: route.files,
            arrived: true,
            short: true,
            ..Route::default()
        };
        return;
    };
    let again = !route.order.is_none_or(|o| !same_business(&o, order));
    let in_time = s.spent < TICK_BUDGET;
    let mut short = goal.layer != layer_wanted(world, band.kind, order);
    let mut found = Vec::new();
    // Nobody goes the long way round a castle after an enemy he did not name.
    let own = get::<Orders>(world, band.id).is_some_and(|o| same_business(&o.now, order));
    let chase = !own && order.task == Task::Attack;
    // Nothing need be looked at for a straight way over open ground.
    let known = Some(paths.search(&lie, from, goal, 0)).filter(|w| w.whole).map(|w| w.points);
    let known = known.or_else(|| with_the_others(world, &lie, band, s, from, goal, order));
    let in_time = in_time || known.is_some();
    if let Some(way) = known {
        found = way;
    } else if in_time && again && !chase && way::shut_in(&lie, paths, goal, from, &mut s.spent) {
        return;
    } else if in_time {
        let way = paths.search(&lie, from, goal, if chase { CHASE_BUDGET } else { ROUTE_BUDGET });
        s.spent += way.looked;
        short |= !way.whole;
        found = way.points;
    }
    if chase && in_time {
        let long: Fx = found.windows(2).map(|w| dist(w[0].at, w[1].at)).sum();
        if short || long > dist(from.at, goal.at) * 2 + fx!("4") {
            found = vec![from, from];
            short = true;
        }
    }
    if order.subject == 0 {
        found = lanes::keep_apart(world, &lie, band, &s.roster, route.files, found);
    }
    // They stay where they stand until there is somewhere better to go.
    if again && (short || !in_time) {
        return;
    }
    let mut points = std::mem::take(&mut route.points);
    // Ranks still follow the last of the old way while the standard turns off it.
    let kept = if from.at == route.anchor { usize::from(route.next).min(points.len()) } else { 0 };
    points.truncate(kept);
    points.drain(..kept.saturating_sub(3));
    let mut laid = Some(*order);
    if in_time {
        points.extend(found);
    } else {
        points.extend([from, goal]);
        laid = None;
    }
    let next = (kept.min(3) + 1) as u16;
    let old = route.heading;
    *route = Route {
        order: laid,
        anchor: from.at,
        layer: from.layer,
        heading: old,
        points,
        next,
        arrived: false,
        short,
        files: route.files,
    };
    if let Some(ahead) = route.points[usize::from(next) - 1..].iter().find(|p| dist2(p.at, from.at) > fx!("0.01")) {
        route.heading = heading_of(ahead.at.sub(from.at));
    }
    ranks::fall_in(band, route, order, from.at == band.middle, s);
}

/// Companies sent off together go by one way: whoever finds a comrade's in sight
/// at both ends falls in with it and need not look for his own.
fn with_the_others(world: &World, lie: &Lie, band: &Band, s: &Scratch, from: Spot, goal: Spot, order: &Order) -> Option<Vec<Spot>> {
    // A short way is soon found, and one's own is better.
    if order.subject != 0 || dist2(from.at, goal.at) < LONG_WAY * LONG_WAY {
        return None;
    }
    let ours = company_def(band.kind);
    let mut best: Option<(Fx, Vec<Spot>)> = None;
    for mate in s.roster.bands.iter().filter(|b| b.owner == band.owner && b.id != band.id) {
        let theirs = company_def(mate.kind);
        let Some(route) = world.get::<Route>(mate.entity) else { continue };
        let together = route.order.is_some_and(|o| o.issued == order.issued && o.task == order.task && o.subject == 0);
        if !together || route.short || route.points.len() < 2 || (ours.domain, ours.role) != (theirs.domain, theirs.role) {
            continue;
        }
        let near = |a: Spot, b: Spot| a.layer == b.layer && dist2(a.at, b.at) < SHARED * SHARED && lie.clear(a.at, b.at, a.layer);
        // Their way from the standard on, and one point before it.
        let points = &route.points[usize::from(route.next).saturating_sub(1).min(route.points.len() - 1)..];
        let Some(off) = points.iter().rposition(|&p| near(p, goal)) else { continue };
        let Some(on) = points[..=off].iter().rposition(|&p| near(from, p)) else { continue };
        // Slantwise onto the leg, not back to where it begins.
        let slant = points.get(on + 1).filter(|n| on < off && n.layer == points[on].layer).map(|n| Spot {
            at: saladin_sim::step_toward(points[on].at, n.at, SHARED, Fx::ZERO).pos,
            layer: n.layer,
        });
        let join = slant.filter(|q| lie.clear(from.at, q.at, from.layer)).unwrap_or(points[on]);
        let way: Vec<Spot> = [from, join].into_iter().chain(points[on + 1..=off.max(on)].iter().copied()).chain([goal]).collect();
        let long: Fx = way.windows(2).map(|w| dist(w[0].at, w[1].at)).sum();
        if best.as_ref().is_none_or(|b| long < b.0) {
            best = Some((long, way));
        }
    }
    best.map(|b| b.1)
}

/// The layer an order would have a company stand on: walls, gatehouses and stairs
/// are held from above, every other building is gone up to and entered.
fn layer_wanted(world: &World, kind: CompanyKind, order: &Order) -> Layer {
    // A ship is boarded from the quay, though a wall may run along it.
    let up = order.task == Task::Occupy
        && get::<Company>(world, order.subject).is_none()
        && company_def(kind).role != Role::Horse
        && world.resource::<Works>().cell(Tile::under(order.at)).is_some_and(|c| {
            c.state == BuildState::Standing
                && matches!(c.kind, BuildingKind::Wall | BuildingKind::Gatehouse | BuildingKind::Stair)
        });
    if up { Layer::Walkway } else { Layer::Ground }
}

/// The layer to make for at present. An enemy's wall is walked up to until
/// something leads up it.
fn level_of(world: &World, band: &Band, order: &Order, now: Layer) -> Layer {
    let works = world.resource::<Works>();
    let place = Tile::under(order.at);
    if order.subject == 0 {
        return if now == Layer::Walkway && works.walkway(place) { now } else { Layer::Ground };
    }
    let wanted = layer_wanted(world, band.kind, order);
    let ours = works.cell(place).is_some_and(|c| c.team == band.team);
    if ours || now == Layer::Walkway || way_up(works, place) { wanted } else { Layer::Ground }
}

fn way_up(works: &Works, place: Tile) -> bool {
    (-LADDERS..=LADDERS)
        .flat_map(|y| (-LADDERS..=LADDERS).map(move |x| place.step(x, y)))
        .filter_map(|t| works.cell(t))
        .any(|c| c.ladder.is_some() || c.state == BuildState::Rubble)
}

fn looks_again(world: &World, band: &Band, order: &Order, tick: u64) -> bool {
    let turn = |every: u64| (tick + band.id).is_multiple_of(every);
    if layer_wanted(world, band.kind, order) == Layer::Walkway && turn(LOOK_UP) {
        return way_up(world.resource::<Works>(), Tile::under(order.at));
    }
    turn(LOOK_AGAIN)
}

/// Walk the standard on along its way.
fn advance(world: &World, lie: &Lie, band: &Band, route: &mut Route, order: &Order, gait: Gait, men: &[Man]) {
    if route.arrived {
        return;
    }
    if order.task == Task::Attack && order.subject != 0 && in_reach_of_wall(world, band, route, order) {
        route.arrived = true;
        route.heading = heading_of(order.at.sub(route.anchor));
        return;
    }
    let here = Tile::under(route.anchor);
    let pace = if order.pace > Fx::ZERO && !gait.runs { order.pace.min(gait.speed) } else { gait.speed };
    let mut left = pace * TICK * lie.pace(here, route.layer) * ranks::patience(band, route, men);
    while let Some(&goal) = route.points.get(usize::from(route.next)) {
        let gap = dist(route.anchor, goal.at);
        let last = usize::from(route.next) + 1 == route.points.len();
        if last && gap < WHEEL && order.subject == 0 && !route.short && turns(route.heading, order.facing) {
            // The line is wheeled out on the last steps, not after them.
            (route.anchor, route.layer) = (goal.at, goal.layer);
            route.next += 1;
            break;
        }
        if gap > left {
            // Hard by an enemy the line faces him, not the last inches of its way.
            route.heading = if order.task == Task::Attack && gap < fx!("2") {
                turn(route.heading, order.facing, 1)
            } else {
                heading_of(goal.at.sub(route.anchor))
            };
            let there = saladin_sim::step_toward(route.anchor, goal.at, left, Fx::ZERO).pos;
            let up = goal.layer != route.layer && Tile::under(there) == Tile::under(goal.at);
            let layer = if up { goal.layer } else { route.layer };
            if shut(lie, route, Tile::under(there), layer) {
                route.order = None;
                return;
            }
            (route.anchor, route.layer) = (there, layer);
            return;
        }
        if shut(lie, route, Tile::under(goal.at), goal.layer) {
            route.order = None;
            return;
        }
        left -= gap;
        (route.anchor, route.layer) = (goal.at, goal.layer);
        route.next += 1;
    }
    route.arrived = true;
    if order.subject == 0 {
        route.heading = order.facing;
    } else if get::<Building>(world, order.subject).is_some() && dist2(order.at, route.anchor) > fx!("0.25") {
        route.heading = heading_of(order.at.sub(route.anchor));
    }
}

fn turns(from: u8, to: u8) -> bool {
    turn(from, to, 1) != to % HEADINGS as u8
}

/// Whether the next tile of a way can no longer be gone onto: a gate has shut, a
/// ladder has been thrown down or something has been built.
fn shut(lie: &Lie, route: &Route, to: Tile, layer: Layer) -> bool {
    let from = Tile::under(route.anchor);
    if layer != route.layer { !lie.climbs(from, route.layer, to) } else { to != from && !lie.open(to, layer) }
}

/// Whether a company sent against a building can already reach it with what it
/// carries.
fn in_reach_of_wall(world: &World, band: &Band, route: &Route, order: &Order) -> bool {
    let Some(b) = get::<Building>(world, order.subject) else { return false };
    let range = company_def(band.kind).range;
    // Near enough for those behind the standard as well.
    let near = range - if band.to - band.from > 1 { DEPTH } else { places(1, 1) };
    range >= super::fight::THROW && b.tiles().any(|t| dist2(t.centre(), route.anchor) <= near * near)
}

fn next_order(world: &mut World, e: Entity, tick: u64) {
    let Some(mut orders) = world.get_mut::<Orders>(e) else { return };
    let keeps = matches!(orders.now.task, Task::Attack | Task::Guard | Task::Occupy | Task::Fill);
    if orders.queue.is_empty() || (keeps && orders.now.subject != 0) {
        return;
    }
    let mut next = orders.queue.remove(0);
    next.issued = tick;
    // A patrol walks its points round and round.
    if orders.now.task == Task::Patrol && next.task == Task::Patrol {
        let done = orders.now;
        orders.queue.push(done);
    }
    orders.now = next;
    if let Some(mut d) = world.get_mut::<DrillState>(e).filter(|d| d.drill == Drill::Brace) {
        d.rise(tick);
    }
}
