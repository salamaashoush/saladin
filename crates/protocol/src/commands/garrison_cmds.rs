use super::{find_owned, occupancy_and_gates};
use crate::components::*;
use crate::{MatchStatuses, Tick, WorldConfig};
use bevy_ecs::prelude::*;
use saladin_sim::*;

/// Twelve fixed eject directions (the TS version probed a cos/sin ring; replaced
/// with a constant table for determinism).
const DIRS12: [(Fx, Fx); 12] = [
    (saladin_sim::fx!("1"), saladin_sim::fx!("0")),
    (saladin_sim::fx!("0.87"), saladin_sim::fx!("0.5")),
    (saladin_sim::fx!("0.5"), saladin_sim::fx!("0.87")),
    (saladin_sim::fx!("0"), saladin_sim::fx!("1")),
    (saladin_sim::fx!("-0.5"), saladin_sim::fx!("0.87")),
    (saladin_sim::fx!("-0.87"), saladin_sim::fx!("0.5")),
    (saladin_sim::fx!("-1"), saladin_sim::fx!("0")),
    (saladin_sim::fx!("-0.87"), saladin_sim::fx!("-0.5")),
    (saladin_sim::fx!("-0.5"), saladin_sim::fx!("-0.87")),
    (saladin_sim::fx!("0"), saladin_sim::fx!("-1")),
    (saladin_sim::fx!("0.5"), saladin_sim::fx!("-0.87")),
    (saladin_sim::fx!("0.87"), saladin_sim::fx!("-0.5")),
];

/// Entities of every unit sheltered in `building`, in GameId order (occupancy is
/// derived from `Unit::garrisoned_in` — there is no separate garrison row here).
pub(crate) fn occupants_of(world: &mut World, building: u64) -> Vec<Entity> {
    let mut q = world.query::<(Entity, &GameId, &Unit)>();
    let mut v: Vec<(u64, Entity)> =
        q.iter(world).filter(|(_, _, u)| u.garrisoned_in == building).map(|(e, g, _)| (g.0, e)).collect();
    v.sort_by_key(|(id, _)| *id);
    v.into_iter().map(|(_, e)| e).collect()
}

pub(crate) fn occupant_count(world: &mut World, building: u64) -> i32 {
    let mut q = world.query::<&Unit>();
    q.iter(world).filter(|u| u.garrisoned_in == building).count() as i32
}

/// Snap a unit back onto the field at the host's edge: the nearest passable tile
/// around the structure so ejected occupants never land on water/inside a wall.
fn field_exit(world: &mut World, owner: u64, host_pos: V2, footprint: i32) -> V2 {
    let seed = world.resource::<WorldConfig>().seed;
    let (occ, gates) = occupancy_and_gates(world, false);
    let passable = |tx: i32, ty: i32| {
        let k = tile_key(tx, ty);
        is_passable(seed, tx, ty) && !occ.contains(&k) && !gate_blocks(&gates, k, owner)
    };
    let safe_exit = |point: V2| {
        let at = nearest_passable_grid(&passable, point.x, point.y);
        if saladin_sim::worldgrid::world_grid(seed).channels().is_some()
            && !domain_point_passable(seed, Domain::Land, at) {
            V2::new(at.x.floor() + fx!("0.5"), at.y.floor() + fx!("0.5"))
        } else { at }
    };
    let r = Fx::from_num(footprint) / Fx::from_num(2) + saladin_sim::fx!("0.6");
    for (dx, dy) in DIRS12 {
        let px = host_pos.x + dx * r;
        let py = host_pos.y + dy * r;
        if passable(px.to_num::<i32>(), py.to_num::<i32>()) {
            return safe_exit(V2::new(px, py));
        }
    }
    safe_exit(host_pos)
}

/// Shelter one of the caller's units inside one of the caller's structures. The
/// unit leaves the field (movement/combat loops skip it, the client hides it)
/// and, if ranged, lends fire to the host. Mirrors the `garrisonUnit` reducer.
pub(crate) fn garrison(world: &mut World, owner: u64, unit: u64, building: u64) {
    begin_entry(world, owner, unit, building, false);
}

/// Take a landing party aboard. The hold is `Unit::garrisoned_in` pointed at a
/// hull, so a passenger leaves the field exactly the way a tower garrison does —
/// and `carry_cargo` then keeps its `Pos` on the hull, which is what makes every
/// other reader of a position (supply, foraging, desertion, the state hash) come
/// out right without a special case anywhere.
pub(crate) fn embark(world: &mut World, owner: u64, units: &[u64], boat: u64) {
    let Some(be) = find_owned(world, owner, boat) else { return };
    let cap = match world.get::<Unit>(be) {
        Some(u) if u.garrisoned_in == 0 => unit_def(u.kind).cargo_cap,
        _ => return,
    };
    if cap <= 0 {
        return;
    }
    let mut remaining = cap - occupant_count(world, boat) - pending_count(world, boat, 0);
    let mut want: Vec<u64> = units.to_vec();
    want.sort_unstable();
    want.dedup();
    for id in want {
        if remaining <= 0 {
            break;
        }
        if id == boat {
            continue;
        }
        if find_owned(world, owner, id).is_some_and(|e| world.get::<EnterTarget>(e).is_some_and(|order| order.host == boat)) {
            continue;
        }
        if begin_entry(world, owner, id, boat, true) { remaining -= 1; }
    }
}

#[derive(Clone, Copy)]
struct EntryHost { id: u64, position: V2, capacity: i32, footprint: i32, reach: Fx, boat: bool }

fn entry_host(world: &mut World, owner: u64, unit: Entity, id: u64) -> Option<EntryHost> {
    let host = find_owned(world, owner, id)?;
    let traveler = world.get::<Unit>(unit)?;
    if traveler.hp <= 0 || traveler.garrisoned_in != 0 || unit_def(traveler.kind).domain != Domain::Land
        || world.get::<MatchId>(unit).map(|m| m.0) != world.get::<MatchId>(host).map(|m| m.0)
        || world.get::<crate::components::Despawn>(host).is_some() { return None; }
    let position = world.get::<Pos>(host)?.pos;
    if let Some(building) = world.get::<Building>(host) {
        if building.hp <= 0 || !operational(building.state) || !can_garrison(unit_def(traveler.kind)) { return None; }
        let def = building_def(building.kind);
        return (def.garrison_cap > 0).then_some(EntryHost { id, position, capacity: def.garrison_cap,
            footprint: def.footprint, reach: Fx::from_num(def.footprint) / Fx::from_num(2) + fx!("1.5"), boat: false });
    }
    let carrier = world.get::<Unit>(host)?;
    let capacity = unit_def(carrier.kind).cargo_cap;
    (carrier.hp > 0 && carrier.garrisoned_in == 0 && capacity > 0).then_some(EntryHost {
        id, position, capacity, footprint: 0, reach: EMBARK_RANGE, boat: true,
    })
}

fn pending_count(world: &mut World, host: u64, except: u64) -> i32 {
    world.query::<(&GameId, &EnterTarget)>().iter(world)
        .filter(|(id, order)| id.0 != except && order.host == host).count() as i32
}

fn entry_points(world: &mut World, owner: u64, from: V2, host: EntryHost) -> (bool, Vec<V2>) {
    let seed = world.resource::<WorldConfig>().seed;
    let (occupied, gates) = occupancy_and_gates(world, false);
    let inside: Vec<_> = if host.boat { Vec::new() } else {
        footprint_tiles(host.footprint, host.position.x, host.position.y).iter().map(|p| tile_key(p.tx, p.ty)).collect()
    };
    let clear = |x: i32, y: i32| {
        let key = tile_key(x, y);
        inside.contains(&key) || ((is_passable(seed, x, y) || (host.boat && is_sailable(seed, x, y)))
            && !occupied.contains(&key) && !gate_blocks(&gates, key, owner))
    };
    let can_enter = |at: V2| dist2(at, host.position) <= host.reach * host.reach
        && clear_straight_line(&clear, at, host.position);
    if can_enter(from) { return (true, Vec::new()); }
    let radius = host.reach.ceil().to_num::<i32>();
    let (x, y) = (host.position.x.to_num::<i32>(), host.position.y.to_num::<i32>());
    let mut points = Vec::new();
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let (tx, ty) = (x + dx, y + dy);
            let key = tile_key(tx, ty);
            let at = V2::new(Fx::from_num(tx) + fx!("0.5"), Fx::from_num(ty) + fx!("0.5"));
            if is_passable(seed, tx, ty) && !occupied.contains(&key) && !gate_blocks(&gates, key, owner)
                && node_reachable(seed, from, at) && can_enter(at) { points.push(at); }
        }
    }
    points.sort_by_key(|p| (dist2(from, *p), tile_key(p.x.to_num(), p.y.to_num())));
    (false, points)
}

fn enter_now(world: &mut World, entity: Entity, host: EntryHost) {
    world.entity_mut(entity).remove::<(EnterTarget, PendingRoute)>();
    if let Some(mut pos) = world.get_mut::<Pos>(entity) { pos.pos = host.position; }
    if let Some(mut unit) = world.get_mut::<Unit>(entity) {
        unit.garrisoned_in = host.id; unit.has_target = false; unit.path.clear(); unit.path_idx = 0;
        unit.attack_target = 0; unit.gather_state = GatherState::Idle; unit.target_node = 0; unit.job_site = 0;
        unit.order = ORDER_NONE; unit.order_target = host.position; unit.home = host.position;
        unit.speed = unit_def(unit.kind).speed;
    }
}

fn begin_entry(world: &mut World, owner: u64, id: u64, host: u64, boat: bool) -> bool {
    let Some(entity) = find_owned(world, owner, id) else { return false };
    let Some(host) = entry_host(world, owner, entity, host).filter(|h| h.boat == boat) else { return false };
    if world.get::<EnterTarget>(entity).is_some_and(|order| order.host == host.id) { return true; }
    if occupant_count(world, host.id) + pending_count(world, host.id, id) >= host.capacity { return false; }
    let Some(from) = world.get::<Pos>(entity).map(|p| p.pos) else { return false };
    let (near, points) = entry_points(world, owner, from, host);
    if near { enter_now(world, entity, host); return true; }
    if points.is_empty() { return false; }
    let retry_at = world.resource::<Tick>().0;
    world.entity_mut(entity).remove::<PendingRoute>();
    world.entity_mut(entity).insert(EnterTarget { host: host.id, retry_at, attempt: 0 });
    if let Some(mut unit) = world.get_mut::<Unit>(entity) {
        unit.has_target = false; unit.path.clear(); unit.path_idx = 0; unit.attack_target = 0;
        unit.gather_state = GatherState::Idle; unit.target_node = 0; unit.job_site = 0;
        unit.order = ORDER_MOVE; unit.order_target = host.position; unit.anchor = from;
        unit.speed = unit_def(unit.kind).speed;
    }
    true
}

pub(crate) fn advance_entries(world: &mut World) {
    let mut entries: Vec<_> = world.query::<(Entity, &GameId, &Owner, &MatchId, &EnterTarget)>().iter(world)
        .map(|(entity, id, owner, mtch, target)| (id.0, entity, owner.0, mtch.0, *target)).collect();
    if entries.is_empty() { return; }
    entries.sort_by_key(|entry| entry.0);
    let tick = world.resource::<Tick>().0;
    let mut requests = Vec::new();
    for (id, entity, owner, mtch, target) in entries {
        if !world.resource::<MatchStatuses>().simulates(mtch) { continue; }
        let valid_order = world.get::<Unit>(entity).is_some_and(|u| u.order == ORDER_MOVE && u.garrisoned_in == 0);
        let host = entry_host(world, owner, entity, target.host);
        if !valid_order {
            world.entity_mut(entity).remove::<(EnterTarget, PendingRoute)>();
            continue;
        }
        let Some(host) = host else {
            world.entity_mut(entity).remove::<(EnterTarget, PendingRoute)>();
            super::unit_cmds::stop(world, owner, &[id]);
            continue;
        };
        if occupant_count(world, host.id) >= host.capacity {
            world.entity_mut(entity).remove::<(EnterTarget, PendingRoute)>();
            super::unit_cmds::stop(world, owner, &[id]);
            continue;
        }
        let Some(from) = world.get::<Pos>(entity).map(|p| p.pos) else { continue };
        let traveling = world.get::<Unit>(entity).is_some_and(|unit| unit.has_target
            && dist2(unit.order_target, host.position) <= host.reach * host.reach);
        if dist2(from, host.position) <= host.reach * host.reach {
            if entry_points(world, owner, from, host).0 { enter_now(world, entity, host); continue; }
        }
        if !traveling && target.retry_at <= tick { requests.push((target.retry_at, id, entity, owner, from, host, target)); }
    }
    requests.sort_by_key(|request| (request.0, request.1));
    for (_, id, entity, owner, from, host, mut target) in requests.into_iter().take(4) {
        let (_, points) = entry_points(world, owner, from, host);
        if points.is_empty() {
            world.entity_mut(entity).remove::<(EnterTarget, PendingRoute)>();
            super::unit_cmds::stop(world, owner, &[id]);
            continue;
        }
        let point = points[target.attempt as usize % points.len()];
        super::unit_cmds::move_unit(world, owner, id, point);
        target.retry_at = tick + 20; target.attempt = target.attempt.wrapping_add(1);
        world.entity_mut(entity).remove::<PendingRoute>().insert(target);
    }
}

/// Put the party ashore. The landing is the legal land tile nearest `target`
/// within `LANDING_REACH` of the hull — no harbour at the far end, which is what
/// makes a beach a second front instead of a docking manoeuvre.
pub(crate) fn disembark(world: &mut World, owner: u64, boat: u64, target: V2) {
    let Some(be) = find_owned(world, owner, boat) else { return };
    if world.get::<Unit>(be).is_none_or(|u| unit_def(u.kind).cargo_cap <= 0) {
        return;
    }
    let Some(bpos) = world.get::<Pos>(be).map(|p| p.pos) else { return };
    let riders = occupants_of(world, boat);
    if riders.is_empty() {
        return;
    }
    let Some(shore) = landing_spot(world, owner, bpos, target) else { return };
    for e in riders {
        if let Some(mut pos) = world.get_mut::<Pos>(e) {
            pos.pos = shore;
        }
        if let Some(mut u) = world.get_mut::<Unit>(e) {
            u.garrisoned_in = 0;
            u.has_target = false;
            u.path = vec![];
            u.path_idx = 0;
            u.attack_target = 0;
            u.home = shore;
        }
    }
}

/// The land tile within `LANDING_REACH` of the hull that lies nearest `target`,
/// ties broken by tile key. `nearest_passable_grid` alone would happily answer
/// with the far side of a headland — a landing has to be off THIS hull.
fn landing_spot(world: &mut World, owner: u64, from: V2, target: V2) -> Option<V2> {
    let seed = world.resource::<WorldConfig>().seed;
    let (occ, gates) = occupancy_and_gates(world, false);
    let passable = |tx: i32, ty: i32| {
        let k = tile_key(tx, ty);
        is_passable(seed, tx, ty) && !occ.contains(&k) && !gate_blocks(&gates, k, owner)
    };
    let r = LANDING_REACH;
    let reach2 = Fx::from_num(r) * Fx::from_num(r);
    let (bx, by) = (from.x.to_num::<i32>(), from.y.to_num::<i32>());
    let half = saladin_sim::fx!("0.5");
    let mut best: Option<(Fx, i32, V2)> = None;
    for dy in -r..=r {
        for dx in -r..=r {
            let (tx, ty) = (bx + dx, by + dy);
            if !passable(tx, ty) {
                continue;
            }
            let c = V2::new(Fx::from_num(tx) + half, Fx::from_num(ty) + half);
            if dist2(from, c) > reach2 {
                continue;
            }
            let d = dist2(c, target);
            let k = tile_key(tx, ty);
            match best {
                Some((bd, bk, _)) if d > bd || (d == bd && k >= bk) => {}
                _ => best = Some((d, k, c)),
            }
        }
    }
    best.map(|(_, _, c)| c)
}

/// Empty a structure: pop every occupant back onto the field at the host edge.
pub(crate) fn ungarrison(world: &mut World, owner: u64, building: u64) {
    if find_owned(world, owner, building).is_none() {
        return;
    }
    eject_all(world, building);
}

/// Return every occupant of `building` to the field. Used by ungarrison and by
/// voluntary demolition (occupants always survive a demolish).
pub(crate) fn eject_all(world: &mut World, building: u64) {
    let host = {
        let mut q = world.query::<(&GameId, &Pos, &Building, &Owner)>();
        q.iter(world)
            .find(|(g, _, _, _)| g.0 == building)
            .map(|(_, p, b, o)| (p.pos, building_def(b.kind).footprint, o.0))
    };
    let Some((host_pos, footprint, owner)) = host else { return };
    for e in occupants_of(world, building) {
        let exit = field_exit(world, owner, host_pos, footprint);
        if let Some(mut pos) = world.get_mut::<Pos>(e) {
            pos.pos = exit;
        }
        if let Some(mut u) = world.get_mut::<Unit>(e) {
            u.garrisoned_in = 0;
            u.has_target = false;
            u.path = vec![];
            u.path_idx = 0;
            u.attack_target = 0;
            u.home = exit;
        }
    }
}
