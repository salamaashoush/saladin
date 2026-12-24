//! Climbing and killing, just enough to play a siege before `march` and `fight`
//! can do either. It redoes the walking of men on walls right after `march`,
//! asks `Works` the same questions they will, and goes away when they answer.

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::*;
use saladin_sim::combat::blow;
use saladin_sim::fortress::Climber;
use saladin_sim::nerve::{NERVE_BREAK, NERVE_MAX, NERVE_RALLY, loss_per_man};
use saladin_sim::*;
use std::collections::BTreeMap;

const TICK: Fx = fx!("0.05");
const CHASE: Fx = fx!("4");

#[derive(Resource, Default)]
struct StandIn {
    climber: Climber,
    ways: BTreeMap<u64, Way>,
    before: Vec<Man>,
    anchors: BTreeMap<u64, V2>,
}

/// Teach a match to climb and to fight.
pub fn install(app: &mut App) {
    app.init_resource::<StandIn>().add_systems(
        SimSchedule,
        (
            remember.after(SimSet::Think).before(SimSet::March).run_if(running),
            walk.after(SimSet::March).before(systems::CastleWork).run_if(running),
            (fight, bury).chain().in_set(SimSet::Fight),
        ),
    );
}

fn running(m: Res<Match>) -> bool {
    m.phase == Phase::Running
}

fn remember(world: &mut World) {
    let before = roll(world);
    let anchors = world.query::<(&GameId, &Route)>().iter(world).map(|(id, r)| (id.0, r.anchor)).collect();
    let mut s = world.resource_mut::<StandIn>();
    (s.before, s.anchors) = (before, anchors);
}

fn walk(world: &mut World) {
    let mut s = std::mem::take(&mut *world.resource_mut::<StandIn>());
    s.walk(world);
    *world.resource_mut::<StandIn>() = s;
}

struct Way {
    order: Order,
    version: u32,
    goal: V2,
    steps: Vec<(Tile, Layer)>,
}

#[derive(Clone, Copy)]
struct Man {
    id: u64,
    e: Entity,
    company: u64,
    team: u8,
    kind: CompanyKind,
    body: Body,
    slot: u8,
}

impl Man {
    fn place(&self) -> (Tile, Layer) {
        (Tile::under(self.body.pos), self.body.layer)
    }
}

fn roll(world: &mut World) -> Vec<Man> {
    let teams: BTreeMap<u64, u8> =
        world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team)).collect();
    let mut all =
        world.query_filtered::<(Entity, &GameId, &Owner, &Body, &Soldier, &Member), Without<Housed>>();
    let mut men: Vec<Man> = all
        .iter(world)
        .map(|(e, id, o, b, s, m)| Man {
            id: id.0,
            e,
            company: m.0,
            team: teams[&o.0],
            kind: s.kind,
            body: *b,
            slot: s.slot,
        })
        .collect();
    men.sort_unstable_by_key(|m| (m.company, m.slot, m.id));
    men
}

impl StandIn {
    fn walk(&mut self, world: &mut World) {
        let now = roll(world);
        for company in now.chunk_by(|a, b| a.company == b.company) {
            let id = company[0].company;
            let (Some(orders), Some(def)) =
                (get::<Orders>(world, id).cloned(), Some(company_def(company[0].kind)))
            else {
                continue;
            };
            let order = orders.now;
            let target = get::<Building>(world, order.subject).copied();
            let halt = order.task == Task::Attack
                && def.range > 2
                && target.is_some_and(|b| {
                    company
                        .iter()
                        .any(|m| b.tiles().any(|t| dist(t.centre(), m.body.pos) <= def.range - fx!("0.5")))
                });
            if halt && let (Some(mut r), Some(old)) = (get_mut::<Route>(world, id), self.anchors.get(&id)) {
                r.anchor = *old;
            }
            let climbs = order.task == Task::Occupy
                && target.is_some_and(|b| {
                    b.standing() && fortress::height(b.kind, b.level) > 0 && b.def().size == (1, 1)
                        || b.kind == BuildingKind::Gatehouse
                });
            // No way by the ground may still be a way over the wall.
            let walled = get::<Route>(world, id).is_some_and(|r| r.retry_at > 0);
            let aloft = climbs
                || order.task == Task::March && walled
                || company.iter().any(|m| m.body.layer == Layer::Walkway);
            let posts = if climbs {
                let b = target.expect("tested above");
                world.resource::<Works>().posts(
                    company[0].team,
                    b.at,
                    company.len(),
                    def.role == Role::Engine,
                )
            } else {
                Vec::new()
            };
            for (n, m) in company.iter().enumerate() {
                let Some(old) = self.before.iter().find(|b| b.id == m.id).copied() else { continue };
                let old = &old;
                let foe = (def.role != Role::Engine).then(|| quarry(world, &now, old)).flatten();
                let body = if halt {
                    old.body
                } else if let Some(foe) =
                    foe.filter(|f| order.task != Task::Attack || dist(f.body.pos, old.body.pos) < 2)
                {
                    chase(world, old, foe, def.speed)
                } else if aloft {
                    let goal =
                        posts.get(n).map(|&p| (p, Layer::Walkway)).unwrap_or((order.at, Layer::Ground));
                    match self.along(world, old, order, goal, def.speed) {
                        Some(b) => b,
                        // No way up yet: gather at the foot of the wall.
                        None if old.body.layer == Layer::Ground => m.body,
                        None => old.body,
                    }
                } else {
                    let pace = world.resource::<Works>().pace(Tile::under(old.body.pos), Layer::Ground);
                    let gone = m.body.pos.sub(old.body.pos).scale(pace);
                    Body { pos: old.body.pos.add(gone), ..m.body }
                };
                if let Some(mut b) = world.get_mut::<Body>(m.e) {
                    *b = body;
                }
            }
        }
    }

    /// One man's step along his own way over both layers, if there is one.
    fn along(&mut self, world: &World, m: &Man, order: Order, goal: (V2, Layer), speed: Fx) -> Option<Body> {
        let (works, map) = (world.resource::<Works>(), world.resource::<Map>());
        let here = m.place();
        let stale = self.ways.get(&m.id).is_none_or(|w| {
            (w.order, w.goal) != (order, goal.0) || (w.version != works.version && w.steps.is_empty())
        });
        if stale {
            let to = (Tile::under(goal.0), goal.1);
            let mut steps = works.route(map, &mut self.climber, m.team, m.kind, here, to);
            steps.reverse();
            self.ways.insert(m.id, Way { order, version: works.version, goal: goal.0, steps });
        }
        let way = self.ways.get_mut(&m.id).expect("just laid");
        let pace = speed * TICK * works.pace(here.0, here.1);
        if let Some(&next) = way.steps.last() {
            if next.0 == here.0 && next.1 == here.1 && dist2(m.body.pos, next.0.centre()) < fx!("0.09") {
                way.steps.pop();
                return Some(m.body);
            }
            if next != here
                && !works.may_step(m.team, here, next, company_def(m.kind).role == Role::Engine)
                && (next.0.tx - here.0.tx).abs() + (next.0.ty - here.0.ty).abs() == 1
            {
                // The ladder went, or the gate shut: look again next time the works change.
                way.steps.clear();
                way.version = works.version;
                return Some(m.body);
            }
            let pos = step_toward(m.body.pos, next.0.centre(), pace, fx!("0.001")).pos;
            let layer = if Tile::under(pos) == next.0 { next.1 } else { m.body.layer };
            return Some(Body { pos, layer, heading: formation::heading_of(pos.sub(m.body.pos)) });
        }
        let there = here == (Tile::under(goal.0), goal.1);
        there.then(|| Body { pos: step_toward(m.body.pos, goal.0, pace, fx!("0.001")).pos, ..m.body })
    }
}

/// The nearest enemy he could walk straight to.
fn quarry<'a>(world: &World, all: &'a [Man], m: &Man) -> Option<&'a Man> {
    let def = company_def(m.kind);
    if def.range > 2 || get::<Nerve>(world, m.company).is_some_and(|n| n.broken) {
        return None;
    }
    let works = world.resource::<Works>();
    all.iter()
        .filter(|e| e.team != m.team && dist2(e.body.pos, m.body.pos) <= CHASE * CHASE)
        .filter(|e| world.resource::<Vision>().spots(m.team, e.company))
        .filter(|e| {
            e.body.layer == m.body.layer
                && pathfinding::clear_straight_line(
                    &|x, y| works.may_stand(m.team, Tile::new(x, y), m.body.layer, false),
                    m.body.pos,
                    e.body.pos,
                )
        })
        .min_by_key(|e| (dist2(e.body.pos, m.body.pos), e.id))
}

fn chase(world: &World, m: &Man, foe: &Man, speed: Fx) -> Body {
    let reach = company_def(m.kind).range * fx!("0.8");
    let gap = dist(m.body.pos, foe.body.pos);
    let heading = formation::heading_of(foe.body.pos.sub(m.body.pos));
    if gap <= reach {
        return Body { heading, ..m.body };
    }
    let (works, map) = (world.resource::<Works>(), world.resource::<Map>());
    let pace = speed * TICK * works.pace(Tile::under(m.body.pos), m.body.layer);
    let open = |p: V2| works.may_stand(m.team, Tile::under(p), m.body.layer, false);
    let pos =
        steer::step_in_domain(map, Domain::Land, &open, m.body.pos, foe.body.pos, pace.min(gap - reach));
    Body { pos, heading, ..m.body }
}

fn fight(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let men = roll(world);
    let mut blows: Vec<(Entity, u64, i32)> = Vec::new();
    for m in &men {
        let def = company_def(m.kind);
        if def.role == Role::Engine
            || !(tick / 4 + m.id).is_multiple_of(u64::from(def.strike_ticks))
            || get::<Nerve>(world, m.company).is_some_and(|n| n.broken)
        {
            continue;
        }
        let works = world.resource::<Works>();
        let bow = def.range > 2;
        let reach = if bow { def.range + works.vantage(m.place().0, m.place().1).range } else { def.range };
        let target = men
            .iter()
            .filter(|e| e.team != m.team && dist2(e.body.pos, m.body.pos) <= reach * reach)
            .filter(|e| bow || works.in_touch(m.place(), e.place()))
            .filter(|e| world.resource::<Vision>().spots(m.team, e.company))
            .min_by_key(|e| (dist2(e.body.pos, m.body.pos), e.id));
        let Some(t) = target else { continue };
        let cover = if bow {
            works
                .cover((m.body.pos, m.body.layer), (t.body.pos, t.body.layer))
                .max(systems::shelter(world, t.company))
        } else {
            Fx::ZERO
        };
        let flank =
            if bow { Fx::ONE } else { formation::facing_multiplier(t.body.heading, t.body.pos, m.body.pos) };
        blows.push((
            t.e,
            t.company,
            blow(def.attack, def.damage, company_def(t.kind).armor, flank * (Fx::ONE - cover)),
        ));
    }
    for (e, company, hp) in blows {
        world.get_mut::<Health>(e).expect("still standing").hp -= hp;
        if let Some(mut n) = get_mut::<Nerve>(world, company) {
            n.last_blow = tick;
        }
    }
}

fn bury(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let mut dead: Vec<(u64, u64, u64)> = world
        .query::<(&GameId, &Member, &Owner, &Health)>()
        .iter(world)
        .filter(|(.., h)| h.hp <= 0)
        .map(|(id, m, o, _)| (id.0, m.0, o.0))
        .collect();
    dead.sort_unstable();
    for (id, company, owner) in dead {
        despawn(world, id);
        get_mut::<Tally>(world, owner).expect("a realm").lost += 1;
        let Some(c) = get::<Company>(world, company).cloned() else { continue };
        let resolve = company_def(c.kind).resolve;
        let mut n = get_mut::<Nerve>(world, company).expect("on every company");
        n.now = (n.now - loss_per_man(i32::from(c.size), resolve)).max(Fx::ZERO);
    }
    let mut ids: Vec<u64> =
        world.query_filtered::<&GameId, With<Company>>().iter(world).map(|id| id.0).collect();
    ids.sort_unstable();
    for id in ids {
        if commands::men_of(world, id).is_empty() {
            despawn(world, id);
            continue;
        }
        let owner = get::<Owner>(world, id).expect("owned").0;
        let seat = {
            let mut q = world.query::<(&Owner, &Building)>();
            q.iter(world).filter(|(o, b)| o.0 == owner && b.def().store).map(|(_, b)| b.centre()).next()
        };
        let mut n = *get::<Nerve>(world, id).expect("on every company");
        if tick >= n.last_blow + 5 * TICKS_PER_SECOND {
            n.now = (n.now + fx!("0.4")).min(NERVE_MAX);
        }
        if !n.broken && n.now < NERVE_BREAK {
            (n.broken, n.breaks) = (true, n.breaks + 1);
            if let (Some(seat), Some(mut o)) = (seat, get_mut::<Orders>(world, id)) {
                *o = Orders::stand(Order { task: Task::Withdraw, ..Order::stand(seat, 0, tick + 1) });
            }
        } else if n.broken && n.now > NERVE_RALLY {
            n.broken = false;
        }
        if *get::<Nerve>(world, id).expect("on every company") != n {
            *get_mut::<Nerve>(world, id).expect("on every company") = n;
        }
    }
}
