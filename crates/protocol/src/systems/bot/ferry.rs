//! Gets companies over water. Whoever plans says where a company is to go; when a
//! sea lies between, its ships fetch it from the shore and set it down on the far
//! side, and from there it goes on by itself.

use super::Desk;
use super::eyes::{FRESH, HOME, foes_near};
use super::hand::{Hand, Own};
use super::marshal::{duty, unsettle};
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::map::RegionId;
use saladin_sim::mind::{Passage, Seen};
use saladin_sim::planner::odds::points;
use saladin_sim::{Fx, Intent, SiteKind, Task, Tile, V2, company_def, dist, fx};

/// Tiles from the quay within which men are at hand to go aboard, and from its
/// place within which a ship is there.
const AT_HAND: Fx = fx!("10");
const MOORED: Fx = fx!("2.5");
/// Tiles from an enemy castle nobody lands or sails in unless he has to.
const BATTERED: Fx = fx!("24");
/// Tiles off his shore from which a ship looks at a rival's seat.
const OFFING: Fx = fx!("20");
/// Ticks after which a rival's coast is worth looking at again.
const STALE: u64 = 240 * TICKS_PER_SECOND;

/// Whether this company still has the water before it on its way there.
pub fn before_water(h: &Hand, b: &Own, to: V2) -> bool {
    b.host != 0 || h.overseas(b.at, to)
}

/// The far shore those who are already over wait at for the others.
pub fn beach(h: &Hand, mind: &Mind, ids: &[u64], to: V2) -> Option<V2> {
    let land = h.land(to)?;
    let p = mind.wits.passages.iter().find(|p| p.to == land)?;
    ids.iter().filter_map(|&id| h.band(id)).any(|b| before_water(h, b, to)).then(|| p.beach.centre())
}

fn leads(p: &Passage, from: RegionId, to: RegionId) -> bool {
    p.from == from && p.to == to
}

/// The shortest way over for somebody at `start`, by shores nobody defends.
fn chart(desk: &mut Desk, h: &Hand, mind: &Mind, start: usize, to: V2) -> Option<Passage> {
    let ground = desk.study.ground();
    let goal = h.land(to)?;
    let foes = mind.sightings.iter().filter(|s| matches!(s.what, Seen::Company { .. }) && h.tick - s.tick < FRESH * 6);
    let shun: Vec<V2> = mind.wits.rivals.iter().map(|r| r.seat.centre()).chain(foes.map(|s| s.at)).collect();
    let field = desk.study.measure(to, None, true, |c| {
        let p = ground.at(c);
        if shun.iter().any(|&s| dist(s, p) <= BATTERED) { 400 } else { 0 }
    });
    let way = ground.way_from(&field, start);
    let [(quay, berth), (beach, off)] = ground.passage(&way)?;
    // Where the way leads over a third country, the first landing is there.
    let landed = h.land(beach.centre()).unwrap_or(goal);
    Some(Passage { from: h.land(quay.centre())?, to: landed, quay, berth, off, beach })
}

fn go(desk: &mut Desk, b: &Own, task: Task, at: V2, subject: u64) {
    let told = b.order.task == task && b.order.subject == subject && dist(b.order.at, at) < 5;
    if !told {
        let intent = Intent { subject, ..Intent::to(task, at) };
        desk.orders.push(PlayerCommand::Order { companies: vec![b.id], intent, queued: false });
    }
}

pub fn sail(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if h.hulls.is_empty() {
        mind.wits.passages.clear();
        return;
    }
    let ground = desk.study.ground();
    let mut used: Vec<Passage> = Vec::new();
    let mut idle: Vec<&Own> = Vec::new();
    for ship in &h.hulls {
        let Some(cargo) = h.bands.iter().find(|b| b.host == ship.id) else {
            idle.push(ship);
            continue;
        };
        let to = duty(mind, cargo.id).map_or(h.seat, |d| d.at);
        let Some(land) = h.land(to) else { continue };
        let known = mind.wits.passages.iter().filter(|p| p.to == land).min_by_key(|p| dist(p.off.centre(), ship.at)).copied();
        let way = known.or_else(|| chart(desk, h, mind, ground.afloat(ship.at)?, to));
        let Some(p) = way else { continue };
        if dist(ship.at, p.off.centre()) <= MOORED {
            desk.orders.push(PlayerCommand::Unload { host: ship.id, to: p.beach.centre() });
            unsettle(mind, cargo.id);
        } else {
            go(desk, ship, Task::March, p.off.centre(), 0);
        }
        used.push(p);
    }
    let mut waiting: Vec<(Passage, u64)> = Vec::new();
    for d in mind.wits.duties.clone() {
        let Some(b) = h.band(d.company).filter(|b| b.host == 0 && !b.broken) else { continue };
        let Some((from, to)) = h.land(b.at).zip(h.land(d.at)).filter(|(a, b)| a != b) else { continue };
        let known = used.iter().chain(&mind.wits.passages).find(|p| leads(p, from, to)).copied();
        let way = known.or_else(|| chart(desk, h, mind, ground.cell(b.at), d.at));
        let Some(p) = way else { continue };
        used.push(p);
        waiting.push((p, b.id));
    }
    used.sort_unstable();
    used.dedup();
    mind.wits.passages = used;
    let boards = |id: u64, ship: u64| {
        h.band(id).is_some_and(|b| b.order.task == Task::Occupy && b.order.subject == ship)
    };
    // Whoever has been told to go aboard is waited for.
    idle.retain(|ship| {
        let Some(i) = waiting.iter().position(|w| boards(w.1, ship.id)) else { return true };
        let (p, _) = waiting.remove(i);
        go(desk, ship, Task::March, p.berth.centre(), 0);
        false
    });
    waiting.sort_by_key(|(p, id)| (*p, h.band(*id).map_or(Fx::MAX, |b| dist(b.at, p.quay.centre())), *id));
    for (p, id) in waiting {
        let Some(b) = h.band(id) else { continue };
        let ship = idle.iter().enumerate().min_by_key(|(_, s)| (dist(s.at, p.berth.centre()), s.id)).map(|(i, s)| (i, *s));
        let near = dist(b.at, p.quay.centre()) <= AT_HAND;
        if let Some((i, ship)) = ship {
            idle.remove(i);
            go(desk, ship, Task::March, p.berth.centre(), 0);
            if near && dist(ship.at, p.berth.centre()) <= MOORED {
                go(desk, b, Task::Occupy, ship.at, ship.id);
                continue;
            }
        }
        if !near {
            go(desk, b, Task::March, p.quay.centre(), 0);
        }
    }
    look_out(desk, h, mind, &idle);
}

/// A ship with nobody to carry looks at the coasts nobody has seen lately, and
/// otherwise lies at home.
fn look_out(desk: &mut Desk, h: &Hand, mind: &Mind, idle: &[&Own]) {
    let ground = desk.study.ground();
    let mut free = idle.iter();
    let city = mind.wits.holdings.iter().filter(|s| s.kind == SiteKind::City).map(|s| (s.at, s.seen));
    let coasts = mind.wits.rivals.iter().map(|r| (r.seat, r.seen)).chain(city);
    let old = |seen: u64| seen == 0 || h.tick - seen > STALE;
    let asked = mind.wits.question;
    let next = coasts.filter(|c| old(c.1) || asked == Some(c.0)).min_by_key(|c| (asked != Some(c.0), c.1, c.0));
    let safe = points(&foes_near(h, mind, h.seat, HOME, FRESH)) == Fx::ZERO;
    if let Some((seat, _)) = next.filter(|_| safe)
        && let Some(ship) = free.next()
        && let Some(start) = ground.afloat(ship.at)
    {
        let field = desk.study.field(seat.centre(), true);
        let way = ground.way_from(&field, start);
        let sea = way.iter().map(|&c| usize::from(c)).take_while(|&c| c >= ground.cells());
        let off = sea.take_while(|&c| dist(ground.at(c), seat.centre()) > OFFING).last();
        if let Some(c) = off {
            go(desk, ship, Task::March, ground.at(c), 0);
        }
    }
    let yard = h.buildings.iter().filter(|p| p.b.standing()).find(|p| p.b.def().raises.iter().any(|&k| company_def(k).role == Role::Hull));
    let home = yard.and_then(|p| saladin_sim::placement::berth(desk.map, p.b.kind, p.b.at, p.b.facing)).map(Tile::centre);
    for ship in free {
        if let Some(at) = home.filter(|&at| dist(at, ship.at) > 6) {
            go(desk, ship, Task::March, at, 0);
        }
    }
}
