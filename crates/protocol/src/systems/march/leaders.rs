//! Commanders, and whoever rides in something else.

use super::*;

const COMMANDER_SPEED: Fx = fx!("3.6");
const LEADER: CompanyKind = CompanyKind::Turcopoles;
/// He follows the way his company went while it is no more than this longer than
/// twice the straight one.
const TRAIL: Fx = fx!("12");
/// A company steps aboard from this close.
const GANGPLANK: Fx = fx!("3.5");

/// Commanders ride behind their company, or alone toward their goal.
pub(super) fn lead(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let mut all: Vec<(u64, Entity, Commander, Body, u64)> = world
        .query_filtered::<(&GameId, Entity, &Commander, &Body, &Owner), Without<Housed>>()
        .iter(world)
        .map(|(id, e, c, b, o)| (id.0, e, *c, *b, o.0))
        .collect();
    all.sort_unstable_by_key(|c| c.0);
    let tick = world.resource::<Tick>().0;
    let mut spent = 0;
    for (id, e, him, body, owner) in all {
        if him.fate != Fate::Free {
            continue;
        }
        let fighting = get::<Contact>(world, him.with).is_some_and(|c| c.foe != 0);
        let banner = get::<Route>(world, him.with).map(|r| {
            // His horse takes no stair: he waits where they went up.
            if r.layer != Layer::Ground {
                let foot = r.points.iter().rev().find(|p| p.layer == Layer::Ground);
                return foot.copied().unwrap_or(Spot::ground(body.pos));
            }
            // Behind the ranks on the march, at their right hand in a fight.
            let ahead = heading_dir(r.heading);
            let place = if fighting {
                V2::new(ahead.y, -ahead.x).scale(places(i64::from(r.files) + 2, 2))
            } else {
                ahead.scale(-places(4, 1))
            };
            Spot::ground(r.anchor.add(place))
        });
        if him.with != 0 && banner.is_none() {
            world.get_mut::<Commander>(e).expect("listed above").with = 0;
        }
        let Some(goal) = banner.or(him.goal.map(Spot::ground)) else { continue };
        if dist2(goal.at, body.pos) < places(1, 2) * places(1, 2) {
            continue;
        }
        let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
        let here = Spot { at: body.pos, layer: body.layer };
        let mut route = world.get_mut::<Route>(e).map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
        let mut paths = std::mem::take(&mut *world.resource_mut::<Paths>());
        let lie = Lie::new(world, &map, world.resource::<Joints>(), team, LEADER);
        let stale = route.points.last().is_none_or(|p| dist2(p.at, goal.at) > STRAY * STRAY || p.layer != goal.layer);
        let walked = usize::from(route.next) >= route.points.len();
        // Where no way leads there now, he looks again only from time to time.
        let waits = route.short && !(tick + id).is_multiple_of(LOOK_AGAIN);
        if (stale || walked) && !waits && spent < TICK_BUDGET {
            let goal = way::beside(&lie, goal, here.at).unwrap_or(here);
            spent += follow_on(&lie, &mut paths, &mut route, here, goal);
        }
        let step = COMMANDER_SPEED * TICK * lie.pace(Tile::under(here.at), here.layer);
        let mut there = here;
        if let Some(&p) = route.points.get(usize::from(route.next)) {
            there = lie.stride(here, saladin_sim::step_toward(here.at, p.at, step, Fx::ZERO).pos, p.layer);
            if dist2(there.at, p.at) < fx!("0.01") {
                route.next += 1;
            }
        }
        let moved = there.at.sub(here.at);
        let heading = if moved.len2() > Fx::ZERO { turn(body.heading, heading_of(moved), 3) } else { body.heading };
        (route.anchor, route.layer, route.heading) = (there.at, there.layer, heading);
        world.insert_resource(paths);
        if let Some(mut r) = world.get_mut::<Route>(e) {
            *r = route;
        }
        *world.get_mut::<Body>(e).expect("listed above") = Body { pos: there.at, heading, layer: there.layer };
    }
}

/// Lengthen the way he is on to where his company has got to, or lay another.
/// Returns the tiles looked at.
fn follow_on(lie: &Lie, paths: &mut Paths, route: &mut Route, here: Spot, goal: Spot) -> usize {
    route.short = false;
    let straight = paths.search(lie, here, goal, 0);
    if straight.whole {
        (route.points, route.next) = (straight.points, 1);
        return 0;
    }
    let walked = usize::from(route.next).saturating_sub(1);
    let left: Fx = route.points.get(walked..).unwrap_or_default().windows(2).map(|w| dist(w[0].at, w[1].at)).sum();
    if let Some(&last) = route.points.last().filter(|_| left > Fx::ZERO && left < dist(here.at, goal.at) * 2 + TRAIL) {
        let on = paths.search(lie, last, goal, CHASE_BUDGET);
        if on.whole {
            route.points.drain(..walked);
            route.next = 1;
            // A corner he can cut is no corner.
            let before = route.points.len().checked_sub(2).map(|n| route.points[n]);
            if on.points.len() == 2
                && route.points.len() > 2
                && before.is_some_and(|b| b.layer == goal.layer && last.layer == goal.layer && lie.clear(b.at, goal.at, goal.layer))
            {
                route.points.pop();
            }
            route.points.extend_from_slice(&on.points[1..]);
            return on.looked;
        }
    }
    let way = paths.search(lie, here, goal, ROUTE_BUDGET);
    (route.points, route.next, route.short) = (way.points, 1, !way.whole);
    way.looked
}

/// Whoever is aboard goes where the hull goes, and a company sent to a hull goes
/// aboard once it stands beside it.
pub(super) fn carry(world: &mut World) {
    let mut boarding: Vec<(u64, u64)> = world
        .query::<(&GameId, &Orders, &Route, &Company)>()
        .iter(world)
        .filter(|(_, o, r, _)| o.now.task == Task::Occupy && o.now.subject != 0 && r.arrived)
        .map(|(id, o, ..)| (id.0, o.now.subject))
        .collect();
    boarding.sort_unstable();
    for (company, hull) in boarding {
        let Some(cargo) = get::<Company>(world, hull).map(|c| company_def(c.kind).cargo) else { continue };
        let friends = get::<Owner>(world, hull) == get::<Owner>(world, company);
        let mut aboard: Vec<u64> = world
            .query::<(&Housed, &Member)>()
            .iter(world)
            .filter(|(h, _)| h.host == hull)
            .map(|(_, m)| m.0)
            .collect();
        aboard.sort_unstable();
        aboard.dedup();
        if !friends || aboard.contains(&company) || aboard.len() >= usize::from(cargo) {
            continue;
        }
        let Some(at) = place_of_subject(world, hull) else { continue };
        let men = commands::men_of(world, company);
        let close = |world: &World, e: Entity| {
            world.get::<Body>(e).is_some_and(|b| dist2(b.pos, at) <= GANGPLANK * GANGPLANK)
        };
        if men.iter().any(|&(_, e)| close(world, e)) {
            for (_, e) in men {
                world.entity_mut(e).insert(Housed { host: hull });
            }
        }
    }
    let mut housed: Vec<(Entity, u64)> = world.query::<(Entity, &Housed)>().iter(world).map(|(e, h)| (e, h.host)).collect();
    housed.sort_unstable_by_key(|h| h.1);
    for (e, host) in housed {
        if let Some(at) = place_of_subject(world, host)
            && let Some(mut b) = world.get_mut::<Body>(e)
            && b.pos != at
        {
            b.pos = at;
        }
    }
}
