//! Ships against ships: rams, boarders, and warships lying off a harbour.

use super::fight::{Wound, Wounds};
use crate::*;
use saladin_sim::ships::{BLOCKADE, GRAPPLE, RUN, boarding, crew, is_warship, ram, touching};
use saladin_sim::{BuildingKind, CompanyKind, Fx, Order, Role, Task, company_def, dist2, fx, hash2_u32, strength_of};

/// Seconds between two runs.
const BEAT: Fx = fx!("0.2");
/// Runs between two blows struck on a deck by the men a company fights with.
const ROUND: u64 = 4;
/// What one company does to another over the side in a round.
const CUT: i32 = 60;

#[derive(Clone, Copy)]
struct Ship {
    id: u64,
    entity: Entity,
    hull: Entity,
    man: u64,
    kind: CompanyKind,
    owner: u64,
    team: u8,
    at: V2,
    heading: u8,
    run: Fx,
    order: Order,
}

fn ships(world: &mut World) -> Vec<Ship> {
    let mut all = world.query::<(Entity, &GameId, &Owner, &Member, &Soldier, &Body)>();
    let mut out: Vec<Ship> = all
        .iter(world)
        .filter(|(.., s, _)| company_def(s.kind).role == Role::Hull)
        .filter_map(|(hull, man, o, m, s, b)| {
            let entity = entity(world, m.0)?;
            Some(Ship {
                id: m.0,
                entity,
                hull,
                man: man.0,
                kind: s.kind,
                owner: o.0,
                team: get::<Realm>(world, o.0).map_or(works::NEUTRAL, |r| r.team),
                at: b.pos,
                heading: b.heading,
                run: s.run,
                order: world.get::<Orders>(entity)?.now,
            })
        })
        .collect();
    out.sort_unstable_by_key(|s| s.id);
    out
}

/// Soldiers carried in a ship, by id, and what they count for in a fight.
fn aboard(world: &mut World, ship: u64) -> (Vec<u64>, Fx) {
    let mut men: Vec<(u64, Fx)> = world
        .query::<(&GameId, &Housed, &Soldier)>()
        .iter(world)
        .filter(|(_, h, _)| h.host == ship)
        .map(|(id, _, s)| (id.0, strength_of(s.kind, 1)))
        .collect();
    men.sort_unstable_by_key(|m| m.0);
    let worth = men.iter().map(|m| m.1).sum();
    (men.into_iter().map(|m| m.0).collect(), worth)
}

/// Rams and boarders. Runs just before the fighting that deals out the wounds.
pub(super) fn grapple(world: &mut World) {
    let all = ships(world);
    let mut held: Vec<u64> = Vec::new();
    for s in all.iter().filter(|s| s.order.task == Task::Attack) {
        let Some(foe) = all.iter().find(|f| f.id == s.order.subject && f.team != s.team) else { continue };
        if get::<Owner>(world, foe.id).map(|o| o.0) != Some(foe.owner) || get::<Owner>(world, s.id).map(|o| o.0) != Some(s.owner) {
            continue;
        }
        let near = touching((s.kind, s.heading), (foe.kind, foe.heading), foe.at.sub(s.at)) + GRAPPLE;
        if dist2(s.at, foe.at) > near * near {
            continue;
        }
        if ram(s.kind) > 0 && s.run >= RUN {
            world.resource_mut::<Wounds>().0.push(Wound { to: foe.man, by: s.id, hurt: ram(s.kind) });
            world.resource_mut::<Chronicle>().0.push(Event::Rammed { ship: foe.id, by: s.id, at: foe.at });
        }
        if let Some(mut man) = world.get_mut::<Soldier>(s.hull)
            && man.run != Fx::ZERO
        {
            man.run = Fx::ZERO;
        }
        if held.contains(&foe.id) {
            continue;
        }
        held.push(foe.id);
        board(world, s, foe);
    }
    for s in all.iter().filter(|s| !held.contains(&s.id)) {
        if let Some(b) = get::<Boarded>(world, s.id).copied() {
            // The planks are cut and the deck is soon their own again.
            let done = b.done - BEAT / 4;
            if done > Fx::ZERO {
                world.entity_mut(s.entity).insert(Boarded { done, ..b });
            } else {
                world.entity_mut(s.entity).remove::<Boarded>();
            }
        }
    }
}

fn board(world: &mut World, ship: &Ship, foe: &Ship) {
    let tick = world.resource::<Tick>().0;
    let ((ours, our_men), (theirs, their_men)) = (aboard(world, ship.id), aboard(world, foe.id));
    let (a, b) = (crew(ship.kind) + our_men, crew(foe.kind) + their_men);
    if (tick / 4 + ship.id).is_multiple_of(ROUND) {
        let mut wounds = world.resource_mut::<Wounds>();
        for (men, might, by) in [(&ours, b, foe.id), (&theirs, a, ship.id)] {
            if !men.is_empty() {
                let to = men[(hash2_u32(tick as i32, by as i32, 41) as usize) % men.len()];
                wounds.0.push(Wound { to, by, hurt: (might * i64::from(CUT)).to_num::<i32>().max(1) });
            }
        }
    }
    let before = get::<Boarded>(world, foe.id).filter(|x| x.by == ship.id).map_or(Fx::ZERO, |x| x.done);
    let done = (before + boarding(a, b) * BEAT).max(Fx::ZERO);
    if done < Fx::ONE {
        world.entity_mut(foe.entity).insert(Boarded { by: ship.id, done });
        return;
    }
    for man in theirs {
        despawn_with_company(world, man);
    }
    world.entity_mut(foe.entity).remove::<Boarded>();
    let heading = world.get::<Body>(foe.hull).map_or(0, |b| b.heading);
    world.entity_mut(foe.entity).insert((Owner(ship.owner), Orders::stand(Order::stand(foe.at, heading, tick)), Contact::default()));
    world.entity_mut(foe.hull).insert(Owner(ship.owner));
    if let Some(mut t) = get_mut::<Tally>(world, foe.owner) {
        t.lost += 1;
    }
    if let Some(mut c) = world.get_mut::<Company>(ship.entity) {
        c.kills = c.kills.saturating_add(1);
    }
    world.resource_mut::<Chronicle>().0.push(Event::ShipTaken { ship: foe.id, from: foe.owner, by: ship.owner, at: foe.at });
}

fn despawn_with_company(world: &mut World, man: u64) {
    let company = get::<Member>(world, man).map(|m| m.0);
    if let Some(mut t) = get::<Owner>(world, man).copied().and_then(|o| get_mut::<Tally>(world, o.0)) {
        t.lost += 1;
    }
    despawn(world, man);
    if let Some(company) = company.filter(|&c| commands::men_of(world, c).is_empty()) {
        despawn(world, company);
    }
}

/// Tiles from a standing harbour of his side within which a ship is mended, and the
/// seconds a wreck takes to be sound again.
const DOCK: Fx = fx!("9");
const REFIT: i32 = 75;

/// Shipwrights at a harbour nobody has shut.
fn refit(world: &mut World) {
    let docks: Vec<(u8, V2)> = {
        let mut all = world.query_filtered::<(&Owner, &Building), Without<Blockaded>>();
        let found: Vec<(u64, V2)> = all
            .iter(world)
            .filter(|(_, b)| b.kind == BuildingKind::Harbour && b.standing())
            .map(|(o, b)| (o.0, b.centre()))
            .collect();
        found.into_iter().filter_map(|(o, at)| Some((get::<Realm>(world, o)?.team, at))).collect()
    };
    let tick = world.resource::<Tick>().0;
    for s in ships(world) {
        let fought = get::<Nerve>(world, s.id).is_some_and(|n| n.last_blow > 0 && tick - n.last_blow < 8 * TICKS_PER_SECOND);
        if fought || !docks.iter().any(|&(team, at)| team == s.team && dist2(at, s.at) <= DOCK * DOCK) {
            continue;
        }
        if let Some(mut h) = world.get_mut::<Health>(s.hull)
            && h.hp < h.max
        {
            h.hp = (h.hp + h.max / REFIT + 1).min(h.max);
        }
    }
}

/// Which harbours enemy warships have shut, and to whom.
pub(super) fn blockade(world: &mut World) {
    let fleet: Vec<Ship> = ships(world).into_iter().filter(|s| is_warship(s.kind)).collect();
    let mut ports: Vec<(u64, Entity, u64, V2)> = world
        .query::<(&GameId, Entity, &Owner, &Building)>()
        .iter(world)
        .filter(|(.., b)| b.kind == BuildingKind::Harbour && b.standing())
        .map(|(id, e, o, b)| (id.0, e, o.0, b.centre()))
        .collect();
    ports.sort_unstable_by_key(|p| p.0);
    for (id, e, owner, at) in ports {
        let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
        let near = |s: &&Ship| dist2(s.at, at) <= BLOCKADE * BLOCKADE;
        let kept = fleet.iter().filter(near).any(|s| s.team == team);
        let by = fleet.iter().filter(near).find(|s| s.team != team).map(|s| s.owner).filter(|_| !kept);
        let was = world.get::<Blockaded>(e).map(|b| b.by);
        match by {
            Some(by) if was.is_none() => {
                world.entity_mut(e).insert(Blockaded { by });
                world.resource_mut::<Chronicle>().0.push(Event::HarbourShut { harbour: id, by });
            }
            None if was.is_some() => {
                world.entity_mut(e).remove::<Blockaded>();
            }
            _ => {}
        }
    }
    refit(world);
}
