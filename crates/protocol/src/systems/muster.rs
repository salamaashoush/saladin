//! Companies out of people, arms and bread. Townsmen walk to the hall and take
//! up arms; the men come out of its door one by one and form at the flag.

use super::work::{Hand, Town, WORK_DT};
use crate::*;
use saladin_sim::labour::Wait;
use saladin_sim::formation::heading_of;
use saladin_sim::labour::{LAST_HANDS, recruits_for};
use saladin_sim::structures::BuildingKind;
use saladin_sim::{Calling, CompanyKind, Domain, Fx, Goods, NodeKind, Order, Task, Tile, company_def, dist2, fx, placement};

/// A company this far from the hall has marched; those still inside form another.
const GONE: Fx = fx!("20");
const REFILL_TICKS: u64 = 4 * TICKS_PER_SECOND;
/// Life of a man in the mail of a great smithy, in hundredths.
const MAIL_PCT: i32 = 120;
const REFILL_PCT: i32 = 60;
/// How close to a store a company must stand to be filled up.
const REFILL_REACH: Fx = fx!("10");

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((muster, refill).chain().after(super::build::build).in_set(SimSet::Work));
}

fn muster(world: &mut World) {
    let map = world.resource::<Map>().clone();
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
    let mut halls: Vec<usize> = Vec::new();
    for (n, p) in town.places.iter().enumerate() {
        if p.yard && p.b.standing() && get::<Yard>(world, p.id).is_some_and(|y| !y.queue.is_empty()) {
            halls.push(n);
        }
    }
    for h in &town.hands {
        if let Errand::Enlisting { at } = h.s.errand
            && !halls.iter().any(|&n| town.places[n].id == at)
        {
            send_home(world, h);
        }
    }
    for n in halls {
        let (id, l, b) = (town.places[n].id, town.places[n].lord, town.places[n].b);
        let mut yard = get::<Yard>(world, id).cloned().unwrap_or_default();
        let mut m = yard.queue[0];
        let def = company_def(m.kind);
        let men = i32::from(def.men);
        let need = recruits_for(m.kind, men) - recruits_for(m.kind, i32::from(m.out));
        // Whoever has no way here must not keep the hall waiting for him.
        let (stranded, enlisted): (Vec<Hand>, Vec<Hand>) =
            town.hands.iter().filter(|h| h.s.errand == Errand::Enlisting { at: id }).partition(|h| h.host == 0 && h.s.wait == Some(Wait::NoWay));
        stranded.iter().for_each(|h| send_home(world, h));
        let short = need - enlisted.len() as i32;
        if short > 0 && !town.places[n].feared {
            call_up(world, &mut town, l, id, b.centre(), short);
        } else if short < 0 {
            enlisted.iter().rev().filter(|h| h.host != id).take((-short) as usize).for_each(|h| send_home(world, h));
        }
        let inside = enlisted.iter().find(|h| h.host == id);
        let takes_one = recruits_for(m.kind, i32::from(m.out) + 1) > recruits_for(m.kind, i32::from(m.out));
        if takes_one && inside.is_none() {
            continue;
        }
        let flag = yard.rally;
        let Some(door) = way_out(&map, &town, n, flag) else { continue };
        m.done += WORK_DT;
        if m.done >= def.raise_secs * i64::from(m.out + 1) / i64::from(def.men) {
            if takes_one && let Some(h) = inside {
                despawn(world, h.id);
            }
            step_forward(world, &map, town.lords[l].id, &b, &mut m, (door, flag), town.lords[l].mail);
        }
        yard.queue[0] = m;
        if m.out >= def.men {
            yard.queue.remove(0);
            world.resource_mut::<Chronicle>().0.push(Event::Raised { company: m.company });
        }
        if let Some(mut y) = get_mut::<Yard>(world, id) {
            *y = yard;
        }
    }
    world.insert_resource(town);
}

fn send_home(world: &mut World, h: &Hand) {
    if let Some(mut s) = world.get_mut::<Settler>(h.entity) {
        *s = Settler { calling: h.s.calling, load: h.s.load, ..Settler::default() };
    }
}

/// Whoever can best be spared: the idle first, craftsmen last.
fn call_up(world: &mut World, town: &mut Town, l: usize, hall: u64, at: V2, short: i32) {
    let short = short.min(town.lords[l].people - LAST_HANDS);
    for _ in 0..short.max(0) {
        let free = |h: &Hand| {
            h.lord == l
                && !h.s.pinned
                && h.host == 0
                && h.s.wait != Some(Wait::NoWay)
                && !matches!(h.s.errand, Errand::Enlisting { .. } | Errand::Sheltering | Errand::Afloat(_))
        };
        let pick = town.hands.iter_mut().filter(|h| free(h)).min_by_key(|h| {
            (h.s.wait.is_none(), h.s.calling == Calling::Craft, h.s.load.is_some(), dist2(h.body.pos, at), h.id)
        });
        let Some(h) = pick else { return };
        h.s = Settler { calling: h.s.calling, load: h.s.load, errand: Errand::Enlisting { at: hall }, ..Settler::default() };
        if let Some(mut s) = world.get_mut::<Settler>(h.entity) {
            *s = h.s;
        }
    }
}

fn way_out(map: &Map, town: &Town, n: usize, flag: Option<V2>) -> Option<V2> {
    let p = &town.places[n];
    if p.b.kind == BuildingKind::Harbour {
        return placement::berth(map, p.b.kind, p.b.at, p.b.facing).map(Tile::centre);
    }
    let middle = Tile::new(map.size() / 2, map.size() / 2).centre();
    town.door(p.dest(), town.lords[p.lord].team, flag.unwrap_or(middle), 0)
}

fn step_forward(world: &mut World, map: &Map, player: u64, hall: &Building, m: &mut Muster, (door, flag): (V2, Option<V2>), mail: bool) {
    let def = company_def(m.kind);
    let near = get::<Route>(world, m.company).is_some_and(|r| dist2(r.anchor, door) <= GONE * GONE || Some(r.anchor) == flag);
    let there = commands::men_of(world, m.company).len();
    // Joined with another, or made whole again, while its last men were arming.
    let full = get::<Company>(world, m.company).is_some_and(|c| there >= usize::from(c.size));
    if get::<Company>(world, m.company).is_none_or(|c| c.kind != m.kind) || !near || full {
        if let Some(mut old) = get_mut::<Company>(world, m.company) {
            old.size = old.size.saturating_sub(def.men - m.out).max(there as u8);
        }
        let ahead = door.sub(hall.centre());
        let facing = heading_of(ahead);
        let size = usize::from(def.men - m.out);
        m.company = setup::new_company(world, player, m.kind, size, door, facing);
        if let Some(mut c) = get_mut::<Company>(world, m.company) {
            c.hired = m.hired;
        }
        if def.domain == Domain::Land {
            let length = ahead.len().max(Fx::ONE);
            let ahead = V2::new(ahead.x / length, ahead.y / length);
            // Companies raised one after another line up side by side.
            let place = i64::from(get::<Company>(world, m.company).map_or(0, |c| c.number) % 5) - 2;
            let at = flag.unwrap_or_else(|| parade(world, map, door, ahead, place));
            let at = map.nearest_reachable(def.domain, door, at, 8).unwrap_or(door);
            let issued = world.resource::<Tick>().0;
            let order = Order { task: Task::March, ..Order::stand(at, facing, issued) };
            let e = entity(world, m.company).expect("just raised");
            world.entity_mut(e).insert(Orders::stand(order));
        }
    }
    join(world, player, m.company, m.kind, door, mail);
    m.out += 1;
    // Of what was really paid: help from outside may have made it cheaper.
    let left = i32::from(def.men - m.out);
    m.paid = m.paid.share(left, left + 1);
}

/// Where a new company draws up when nobody set a flag: open ground before the
/// door, on this side of any water and clear of the trees.
fn parade(world: &mut World, map: &Map, door: V2, ahead: V2, place: i64) -> V2 {
    let near = |p: V2, reach: i64| dist2(p, door) < Fx::from_num(reach * reach);
    let trees: Vec<V2> =
        world.query::<&Node>().iter(world).filter(|n| n.kind == NodeKind::Timber && near(n.at, 24)).map(|n| n.at).collect();
    let works = world.resource::<Works>();
    let spot = |deep: i64, aside: i64| {
        let across = V2::new(-ahead.y, ahead.x).scale(Fx::from_num(aside * 4));
        door.add(ahead.scale(Fx::from_num(deep))).add(across)
    };
    let room = |p: V2| {
        let under = Tile::under(p);
        let bare = (-1..=1).all(|dy| (-1..=1).all(|dx| works.cell(under.step(dx, dy)).is_none()));
        bare && map.segment_clear(Domain::Land, door, p) && !trees.iter().any(|&t| dist2(t, p) < 9)
    };
    // Its own place in the row first, then the row's other places, then further out.
    let places = [5, 8, 11].into_iter().flat_map(|deep| [0, 1, -1, 2, -2, 3, -3].map(|off| spot(deep, place + off)));
    places.into_iter().find(|&p| room(p)).unwrap_or(spot(5, place))
}

fn join(world: &mut World, player: u64, company: u64, kind: CompanyKind, at: V2, mail: bool) {
    let last = commands::men_of(world, company).last().and_then(|m| world.get::<Soldier>(m.1)).map(|s| s.slot);
    let slot = last.map_or(0, |s| s + 1);
    let facing = get::<Route>(world, company).map_or(0, |r| r.heading);
    let hp = company_def(kind).hp;
    let hp = if mail { hp * MAIL_PCT / 100 } else { hp };
    spawn(world, (Owner(player), Member(company), Soldier::new(kind, slot), Body::at(at, facing), Health::full(hp)));
    if let Some(mut t) = get_mut::<Tally>(world, player) {
        t.raised += 1;
    }
}

/// A battered company resting at a store is made whole again, man by man.
fn refill(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let mut due: Vec<(u64, u64, CompanyKind, u8, V2)> = world
        .query::<(&GameId, &Owner, &Company, &Route)>()
        .iter(world)
        .filter(|(id, _, c, _)| c.refilling && c.kind != CompanyKind::Levy && (tick / 4 + id.0).is_multiple_of(REFILL_TICKS / 4))
        .map(|(id, o, c, r)| (id.0, o.0, c.kind, c.size, r.anchor))
        .collect();
    if due.is_empty() {
        return;
    }
    due.sort_unstable_by_key(|d| d.0);
    let town = world.remove_resource::<Town>().unwrap_or_default();
    for (id, owner, kind, size, at) in due {
        let men = commands::men_of(world, id).len();
        let store = town
            .places
            .iter()
            .filter(|p| town.lords[p.lord].id == owner && p.b.standing() && p.b.def().store)
            .filter(|p| dist2(p.b.centre(), at) <= REFILL_REACH * REFILL_REACH)
            .min_by_key(|p| (dist2(p.b.centre(), at), p.id));
        let Some(store) = store.filter(|_| men > 0 && men < usize::from(size)) else { continue };
        let team = town.lords[store.lord].team;
        let Some(door) = town.door(store.dest(), team, at, 0) else { continue };
        let def = company_def(kind);
        // Rounded up, or arms at one a man would be given away.
        let whole = 100 * i32::from(def.men);
        let price = Goods(def.price.0.map(|v| (v * REFILL_PCT + whole - 1) / whole));
        let paid = get_mut::<Treasury>(world, owner).is_some_and(|mut t| t.0.pay(&price));
        if !paid {
            continue;
        }
        if let Some(mut c) = get_mut::<Company>(world, id) {
            c.kills = (u32::from(c.kills) * men as u32 / (men as u32 + 1)) as u16;
        }
        join(world, owner, id, kind, door, town.lords[store.lord].mail);
    }
    world.insert_resource(town);
}

/// What the first company in a hall's queue is short of, in townsmen.
pub(super) fn people_short(yard: &Yard, enlisted: i32) -> i32 {
    yard.queue.first().map_or(0, |m| {
        let men = i32::from(company_def(m.kind).men);
        recruits_for(m.kind, men) - recruits_for(m.kind, i32::from(m.out)) - enlisted
    })
}

