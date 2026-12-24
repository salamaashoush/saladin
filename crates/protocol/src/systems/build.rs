//! Drawings become buildings: materials carried to the plot let labour be done,
//! and the piece rises with both.

use super::work::{Town, WORK_DT};
use crate::*;
use saladin_sim::farming::build_rate;
use saladin_sim::structures::{GREAT_CAUSE, hp_at, price_at};
use saladin_sim::{BuildState, BuildingKind, Fx, Goods, placement};

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(build.after(super::work::work).in_set(SimSet::Work));
}

pub(super) fn build(world: &mut World) {
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
    for p in &mut town.places {
        let Some(mut r) = p.raising.clone() else { continue };
        if p.crew == 0 && !(p.b.state == BuildState::Blueprint && r.paid != Goods::NONE) {
            continue;
        }
        if p.b.state == BuildState::Blueprint && !break_ground(world, p.id, &mut p.b) {
            refund(world, town.lords[p.lord].id, &r.paid);
            despawn(world, p.id);
            continue;
        }
        let (price, secs) = p.job();
        let step = (build_rate(p.crew) * WORK_DT).min(p.labour_ready());
        r.done += step;
        let full = if p.b.standing() { hp_at(p.b.kind, p.b.level + 1) - p.hp.max } else { hp_at(p.b.kind, p.b.level) };
        let share = |done: Fx| if secs > Fx::ZERO { (Fx::from_num(full) * (done / secs)).to_num::<i32>() } else { full };
        if !p.b.standing() {
            p.hp.max = full;
        }
        let e = p.entity;
        if r.done < secs || !r.paid.covers(&price) {
            // What was knocked down while it rose stays down.
            if !p.b.standing() {
                p.hp.hp += share(r.done) - share(r.done - step);
            }
            world.entity_mut(e).insert((r, p.hp));
            continue;
        }
        if p.b.standing() {
            p.b.level += 1;
            p.hp = Health { hp: p.hp.hp + full, max: p.hp.max + full };
        } else {
            p.b.state = BuildState::Standing;
            p.hp.hp = (p.hp.hp + share(r.done) - share(r.done - step)).clamp(1, full);
        }
        world.entity_mut(e).remove::<Raising>().insert((p.b, p.hp));
        setup::furnish(world, p.id);
        world.resource_mut::<Chronicle>().0.push(Event::Finished { building: p.id });
        if p.b.kind == BuildingKind::GreatWork {
            let (owner, stage) = (town.lords[p.lord].id, p.b.level);
            if let Some(mut c) = get_mut::<Cause>(world, owner) {
                c.left += GREAT_CAUSE[usize::from(stage) - 1];
            }
            world.resource_mut::<Chronicle>().0.push(Event::Hallowed { building: p.id, owner, stage });
        }
        if let Some(mut t) = world.get_mut::<Tally>(town.lords[p.lord].entity) {
            t.built += 1;
        }
    }
    world.insert_resource(town);
}

/// Clear the plot of what the new piece replaces and begin. False when somebody
/// else has built there since it was drawn.
fn break_ground(world: &mut World, id: u64, b: &mut Building) -> bool {
    let Some(&Owner(owner)) = get::<Owner>(world, id) else { return false };
    let mut old: Vec<u64> = Vec::new();
    for t in b.tiles() {
        let Some(c) = world.resource::<Works>().cell(t).copied() else { continue };
        if c.state != BuildState::Rubble && !(c.owner == owner && placement::replaces(b.kind, c.kind)) {
            return false;
        }
        old.push(c.id);
    }
    old.sort_unstable();
    old.dedup();
    for piece in old {
        if let (Some(was), Some(&hp)) = (get::<Building>(world, piece).copied(), get::<Health>(world, piece))
            && was.standing()
        {
            refund(world, owner, &price_at(was.kind, was.level).share(hp.hp, hp.max.max(1)));
        }
        despawn(world, piece);
    }
    b.state = BuildState::Rising;
    if let Some(mut row) = get_mut::<Building>(world, id) {
        *row = *b;
    }
    Works::rebuild(world);
    true
}

fn refund(world: &mut World, player: u64, goods: &Goods) {
    if let Some(mut t) = get_mut::<Treasury>(world, player) {
        t.0.add_all(goods);
    }
}
