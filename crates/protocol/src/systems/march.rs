//! One path per company. Its standard walks the path and every man steers to
//! his place around it, so a click is answered on the tick that applies it.

use crate::commands::place_of_subject;
use crate::*;
use saladin_sim::battle_line::{default_files, pitch, slot_at};
use saladin_sim::formation::heading_of;
use saladin_sim::steer::step_in_domain;
use saladin_sim::{
    AStar, CompanyKind, Domain, Fx, Layer, Order, Role, Shape, Task, Tile, company_def, dist, dist2, fx,
    step_toward,
};

const TICK: Fx = fx!("0.05");
/// Men may outpace the standard to catch up with it.
const HURRY: Fx = fx!("1.25");
/// The standard waits when the middle of its men falls this far behind.
const LEASH: Fx = fx!("5");
/// More than there are tiles, so that any place one can walk to has a way there.
const ROUTE_BUDGET: usize = 160_000;
const RETRY: u64 = TICKS_PER_SECOND;
/// Something followed must stray this far before the path is laid again.
const STRAY: Fx = fx!("1.5");

#[derive(Resource, Default)]
struct Paths(AStar);

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((march, lead, carry).chain().in_set(SimSet::March));
}

struct Man {
    entity: Entity,
    slot: i32,
    body: Body,
}

fn march(world: &mut World) {
    world.init_resource::<Paths>();
    let tick = world.resource::<Tick>().0;
    let map = world.resource::<Map>().clone();
    let mut companies: Vec<(u64, Entity, u64, CompanyKind)> = world
        .query::<(&GameId, Entity, &Owner, &Company)>()
        .iter(world)
        .map(|(id, e, o, c)| (id.0, e, o.0, c.kind))
        .collect();
    companies.sort_unstable_by_key(|c| c.0);
    for (id, e, owner, kind) in companies {
        let men: Vec<Man> = commands::men_of(world, id)
            .into_iter()
            .filter(|(_, m)| world.get::<Housed>(*m).is_none())
            .filter_map(|(_, m)| {
                let slot = i32::from(world.get::<Soldier>(m)?.slot);
                Some(Man { entity: m, slot, body: *world.get::<Body>(m)? })
            })
            .collect();
        if men.is_empty() {
            continue;
        }
        follow_subject(world, e, tick);
        let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
        let (Some(mut orders), Some(mut route)) =
            (world.get::<Orders>(e).cloned(), world.get::<Route>(e).cloned())
        else {
            continue;
        };
        let middle = middle_of(&men);
        let before = (orders.clone(), route.clone());
        let fresh = orders.now.issued == tick;
        if route.order != Some(orders.now) && (fresh || tick >= route.retry_at) {
            let start = foothold(&men, middle);
            if !lay(world, &map, &mut route, &orders.now, (team, kind), start) {
                route.retry_at = tick + RETRY;
            }
        }
        let thirst = world.get::<Supply>(e).map_or(Fx::ZERO, |s| s.thirst);
        advance_standard(&mut route, &orders.now, kind, &men, saladin_sim::water::pace(thirst));
        if route.arrived && route.order == Some(orders.now) {
            next_order(&mut orders, tick);
        }
        let moves = steer(world.resource::<Works>(), &map, &men, &route, &orders.now, kind, team);
        for (entity, body) in moves {
            if let Some(mut b) = world.get_mut::<Body>(entity) {
                *b = body;
            }
        }
        if before.0 != orders && let Some(mut o) = world.get_mut::<Orders>(e) {
            *o = orders;
        }
        if before.1 != route && let Some(mut r) = world.get_mut::<Route>(e) {
            *r = route;
        }
    }
}

fn middle_of(men: &[Man]) -> V2 {
    let n = Fx::from_num(men.len() as i32);
    let sum = men.iter().fold(V2::ZERO, |a, m| a.add(m.body.pos));
    V2::new(sum.x / n, sum.y / n)
}

/// Keep an order about a moving thing pointed at where it is now.
fn follow_subject(world: &mut World, company: Entity, tick: u64) {
    let Some(o) = world.get::<Orders>(company) else { return };
    let now = o.now;
    if now.subject == 0 {
        return;
    }
    let at = place_of_subject(world, now.subject);
    let mut orders = world.get_mut::<Orders>(company).expect("read above");
    match at {
        Some(at) if dist2(at, now.at) > STRAY * STRAY => orders.now.at = at,
        Some(_) => {}
        None => orders.now = Order { task: Task::Hold, subject: 0, issued: tick, ..now },
    }
}

/// Whether a man of `team` may cross a tile on foot, given what is built there.
/// A friendly gate counts as a way through even while it is shut.
fn way_through(works: &Works, team: u8, engine: bool, t: Tile) -> bool {
    works.may_stand(team, t, Layer::Ground, engine)
        || works.cell(t).is_some_and(|c| {
            c.team == team && matches!(saladin_sim::structure_def(c.kind).footing, saladin_sim::structures::Footing::Gate(_))
        })
}

/// A route on foot or afloat for `team`, around everything built.
pub fn path_between(world: &World, astar: &mut AStar, team: u8, kind: CompanyKind, from: V2, to: V2) -> Vec<V2> {
    let (map, works, def) = (world.resource::<Map>(), world.resource::<Works>(), company_def(kind));
    let engine = def.role == Role::Engine;
    let open = |t: Tile| def.domain == Domain::Sea || way_through(works, team, engine, t);
    if !map.connected(def.domain, from, to) {
        return Vec::new();
    }
    map.route(astar, def.domain, &open, from, to, ROUTE_BUDGET)
}

/// Where the standard sets out from: beside the man in the midst of the rest.
/// Their middle itself may lie across a rock that none of them can see past.
fn foothold(men: &[Man], middle: V2) -> V2 {
    men.iter().min_by_key(|m| (dist2(m.body.pos, middle), m.slot)).map_or(middle, |m| m.body.pos)
}

/// Lay the way to an order's place. False when there is none.
fn lay(
    world: &mut World,
    map: &Map,
    route: &mut Route,
    order: &Order,
    (team, kind): (u8, CompanyKind),
    from: V2,
) -> bool {
    let Some(goal) = beside(world, map, order, team, kind, from) else { return false };
    let mut astar = std::mem::take(&mut world.resource_mut::<Paths>().0);
    let points = path_between(world, &mut astar, team, kind, from, goal);
    world.resource_mut::<Paths>().0 = astar;
    if points.is_empty() && dist2(from, goal) >= fx!("0.25") {
        return false;
    }
    *route = Route { order: Some(*order), anchor: from, heading: route.heading, points, ..Route::default() };
    true
}

/// Where to stand for an order whose own point cannot be stood on: the open tile
/// nearest to it, on the mover's side.
fn beside(world: &World, map: &Map, order: &Order, team: u8, kind: CompanyKind, from: V2) -> Option<V2> {
    let def = company_def(kind);
    let engine = def.role == Role::Engine;
    let works = world.resource::<Works>();
    let ok = |t: Tile| {
        map.point_clear(def.domain, t.centre())
            && (def.domain == Domain::Sea || works.may_stand(team, t, Layer::Ground, engine))
            && map.connected(def.domain, from, t.centre())
    };
    let home = Tile::under(order.at);
    if ok(home) && map.point_clear(def.domain, order.at) {
        return Some(order.at);
    }
    (-8..=8)
        .flat_map(|dy| (-8..=8).map(move |dx| home.step(dx, dy)))
        .filter(|&t| ok(t))
        .min_by_key(|t| (dist2(t.centre(), order.at), dist2(t.centre(), from), *t))
        .map(Tile::centre)
}

fn advance_standard(route: &mut Route, order: &Order, kind: CompanyKind, men: &[Man], fresh: Fx) {
    if route.order != Some(*order) || route.arrived {
        return;
    }
    // The standard waits for half its men, not for the one caught behind a rock.
    let up = men.iter().filter(|m| dist2(m.body.pos, route.anchor) <= LEASH * LEASH).count();
    if up * 2 < men.len() {
        return;
    }
    let own = company_def(kind).speed;
    let pace = if order.pace > Fx::ZERO { order.pace.min(own) } else { own };
    let mut left = pace * fresh * TICK;
    while let Some(&goal) = route.points.get(usize::from(route.next)) {
        let gap = dist(route.anchor, goal);
        if gap > left {
            route.heading = heading_of(goal.sub(route.anchor));
            route.anchor = step_toward(route.anchor, goal, left, fx!("0.001")).pos;
            return;
        }
        left -= gap;
        route.anchor = goal;
        route.next += 1;
    }
    route.arrived = true;
    route.heading = order.facing;
}

fn next_order(orders: &mut Orders, tick: u64) {
    let keeps = matches!(orders.now.task, Task::Attack | Task::Guard | Task::Occupy | Task::Fill);
    if orders.queue.is_empty() || (keeps && orders.now.subject != 0) {
        return;
    }
    let mut next = orders.queue.remove(0);
    next.issued = tick;
    // A patrol walks its points round and round.
    if orders.now.task == Task::Patrol && next.task == Task::Patrol {
        orders.queue.push(orders.now);
    }
    orders.now = next;
}

fn steer(
    works: &Works,
    map: &Map,
    men: &[Man],
    route: &Route,
    order: &Order,
    kind: CompanyKind,
    team: u8,
) -> Vec<(Entity, Body)> {
    let def = company_def(kind);
    let engine = def.role == Role::Engine;
    let count = men.len() as i32;
    let files = if order.files == 0 { default_files(count) } else { order.files };
    let shape = if route.arrived { order.shape } else { marching_shape(order.shape) };
    let spread = pitch(kind);
    let step = def.speed * TICK * HURRY;
    let mut out = Vec::new();
    for m in men {
        // What a man already stands on never holds him: a wall may rise round him.
        let under = Tile::under(m.body.pos);
        let open = |p: V2| {
            let t = Tile::under(p);
            t == under || def.domain == Domain::Sea || way_through(works, team, engine, t)
        };
        let clear = |a: V2, b: V2| {
            map.segment_clear(def.domain, a, b)
                && saladin_sim::pathfinding::clear_straight_line(
                    &|x, y| def.domain == Domain::Sea || Tile::new(x, y) == under || way_through(works, team, engine, Tile::new(x, y)),
                    a,
                    b,
                )
        };
        let place = slot_at(route.anchor, route.heading, shape, m.slot, count, files, spread);
        let goal = if clear(route.anchor, place) { place } else { route.anchor };
        // Out of sight of his place he follows the way the standard went.
        let trail = route.points[..usize::from(route.next).min(route.points.len())].iter().rev();
        let goal = [goal, route.anchor]
            .into_iter()
            .chain(trail.copied())
            .find(|&g| clear(m.body.pos, g))
            .unwrap_or(goal);
        if dist2(m.body.pos, goal) < fx!("0.0025") {
            if m.body.heading != route.heading {
                out.push((m.entity, Body { heading: route.heading, ..m.body }));
            }
            continue;
        }
        let pos = step_in_domain(map, def.domain, &open, m.body.pos, goal, step);
        if pos != m.body.pos {
            let heading = heading_of(pos.sub(m.body.pos));
            out.push((m.entity, Body { pos, heading, ..m.body }));
        }
    }
    out
}

/// A square is for standing; on the move it goes in line.
fn marching_shape(shape: Shape) -> Shape {
    if shape == Shape::Square { Shape::Line } else { shape }
}

/// Commanders ride with their company, or alone toward their goal.
fn lead(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let mut all: Vec<(u64, Entity, Commander, Body, u64)> = world
        .query_filtered::<(&GameId, Entity, &Commander, &Body, &Owner), Without<Housed>>()
        .iter(world)
        .map(|(id, e, c, b, o)| (id.0, e, *c, *b, o.0))
        .collect();
    all.sort_unstable_by_key(|c| c.0);
    for (_, e, him, body, owner) in all {
        if him.fate != Fate::Free {
            continue;
        }
        let banner = get::<Route>(world, him.with).map(|r| (r.anchor, r.heading));
        if him.with != 0 && banner.is_none() {
            world.get_mut::<Commander>(e).expect("listed above").with = 0;
        }
        let Some(goal) = banner.map(|b| b.0).or(him.goal) else { continue };
        if dist2(goal, body.pos) < fx!("0.25") {
            continue;
        }
        let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
        let step = COMMANDER_SPEED * TICK;
        let mut astar = std::mem::take(&mut world.resource_mut::<Paths>().0);
        let next = if map.segment_clear(Domain::Land, body.pos, goal) {
            Some(goal)
        } else {
            path_between(world, &mut astar, team, CompanyKind::Turcopoles, body.pos, goal).first().copied()
        };
        world.resource_mut::<Paths>().0 = astar;
        let Some(next) = next else { continue };
        let works = world.resource::<Works>();
        let open = |p: V2| Tile::under(p) == Tile::under(body.pos) || way_through(works, team, false, Tile::under(p));
        let pos = step_in_domain(&map, Domain::Land, &open, body.pos, next, step);
        if pos != body.pos {
            let heading = heading_of(pos.sub(body.pos));
            *world.get_mut::<Body>(e).expect("listed above") = Body { pos, heading, ..body };
        }
    }
}

const COMMANDER_SPEED: Fx = fx!("3.6");

/// Whoever is aboard goes where the hull goes.
fn carry(
    mut housed: Query<(&Housed, &mut Body)>,
    index: Res<GameIndex>,
    companies: Query<&Route>,
    buildings: Query<&Building>,
) {
    for (h, mut b) in &mut housed {
        let Some(host) = index.get(h.host) else { continue };
        let at = companies.get(host).map(|r| r.anchor).or_else(|_| buildings.get(host).map(Building::centre));
        if let Ok(at) = at
            && b.pos != at
        {
            b.pos = at;
        }
    }
}
