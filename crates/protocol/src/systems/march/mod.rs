//! One way per company. Its standard walks it and every man keeps his place in
//! ranks that follow, so a click is answered on the tick that applies it.

mod leaders;
mod ranks;
mod way;

pub use way::path_between;

use super::roster::{Band, Roster};
use crate::commands::{place_of_subject, refuge};
use crate::*;
use ranks::{Gait, Goal};
use saladin_sim::battle_line::default_files;
use saladin_sim::formation::{heading_dir, heading_of};
use saladin_sim::steer::turn;
use saladin_sim::{
    AStar, BuildState, BuildingKind, CompanyKind, Domain, Drill, Fx, Layer, Order, Role, Shape, Spot, Task, Tile, company_def,
    Ground, dist, dist2, fx,
};
use way::{Joints, Lie};

const TICK: Fx = fx!("0.05");
/// Tiles one search may look at, and all searches of a tick together. A company
/// left over sets off by eye and finds its way on the next tick.
const ROUTE_BUDGET: usize = 40_000;
const TICK_BUDGET: usize = 20_000;
const CHASE_BUDGET: usize = 2_000;
/// Something followed must stray this far before the way is laid again.
const STRAY: Fx = fx!("1.5");
/// Ticks between two looks for a way that was not there, and for one up a wall
/// where a ladder or a heap of stones has shown itself.
const LOOK_AGAIN: u64 = 100;
const LOOK_UP: u64 = 20;
/// How far along the wall from the piece they were sent to men look for a way up.
const LADDERS: i32 = 3;
/// How far behind its standard a company's last rank stands.
const DEPTH: Fx = fx!("1.5");
/// How far a feigned flight goes.
const FEIGN: i32 = 12;

#[derive(Resource, Default)]
struct Paths(AStar);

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
}

impl Affairs {
    fn of(world: &World, company: Entity) -> Option<Affairs> {
        let orders = world.get::<Orders>(company)?.now;
        let role = company_def(world.get::<Company>(company)?.kind).role;
        Some(Affairs {
            orders,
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
    if gait.halted && !gait.rooted {
        // A line locked in a fight wheels slowly, so a blow from the side stays one.
        if tick.is_multiple_of(4) {
            route.heading = turn(route.heading, will.facing, 1);
        }
    } else if !gait.rooted && (new_way || route.short && looks_again(world, band, &will, tick)) {
        let mut astar = std::mem::take(&mut world.resource_mut::<Paths>().0);
        lay(world, map, band, s, &mut astar, &mut route, &will);
        world.resource_mut::<Paths>().0 = astar;
    }
    let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
    if !gait.rooted && !gait.halted {
        advance(world, &lie, band, &mut route, &will, gait);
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
fn lay(world: &World, map: &Map, band: &Band, s: &mut Scratch, astar: &mut AStar, route: &mut Route, order: &Order) {
    let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
    let men = &s.roster.men[band.men()];
    let front = Spot { at: men[0].body.pos, layer: men[0].body.layer };
    let in_ranks = route.order.is_some() && dist2(route.anchor, band.middle) < fx!("9") && route.layer == front.layer;
    let from = if order.subject != 0 && in_ranks && order.task == Task::Attack {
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
    if in_time {
        let way = astar.search(&lie, from, goal, if chase { CHASE_BUDGET } else { ROUTE_BUDGET });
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

/// The layer an order would have a company stand on: walls, gatehouses and stairs
/// are held from above, every other building is gone up to and entered.
fn layer_wanted(world: &World, kind: CompanyKind, order: &Order) -> Layer {
    let up = order.task == Task::Occupy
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
fn advance(world: &World, lie: &Lie, band: &Band, route: &mut Route, order: &Order, gait: Gait) {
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
    let mut left = pace * TICK * lie.pace(here, route.layer) * ranks::patience(band, route);
    while let Some(&goal) = route.points.get(usize::from(route.next)) {
        let gap = dist(route.anchor, goal.at);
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
    let near = range - if band.to - band.from > 1 { DEPTH } else { fx!("0.5") };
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
}
