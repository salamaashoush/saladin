//! What must never be true, asked of a running match. Tests ask it, and so does
//! a soak that watches bots play.

use crate::*;
use saladin_sim::{Domain, Tile, company_def};

/// Every broken rule, in words. Reads only.
pub fn check(world: &World) -> Vec<String> {
    let mut out = Vec::new();
    let Some(map) = world.get_resource::<Map>() else { return out };
    if let Some(mut q) = world.try_query_filtered::<(&GameId, &Body, Option<&Soldier>, Option<&Settler>), Without<Housed>>() {
        for (id, b, s, hand) in q.iter(world) {
            let afloat = hand.is_some_and(|h| matches!(h.errand, Errand::Afloat(_)));
            let domain = if afloat { Domain::Sea } else { s.map_or(Domain::Land, |s| company_def(s.kind).domain) };
            if !map.point_clear(domain, b.pos) {
                out.push(format!("{} stands off its ground at {:?}", id.0, Tile::under(b.pos)));
            }
        }
    }
    if let Some(mut q) = world.try_query::<(&GameId, &Member)>() {
        for (id, m) in q.iter(world) {
            if get::<Company>(world, m.0).is_none() {
                out.push(format!("{} serves in {}, which is gone", id.0, m.0));
            }
        }
    }
    if let Some(mut q) = world.try_query::<(&GameId, &Company, &Orders)>() {
        for (id, c, o) in q.iter(world) {
            let men = commands::men_of(world, id.0);
            if men.is_empty() || men.len() > saladin_sim::companies::COMPANY_MAX {
                out.push(format!("company {} has {} men", id.0, men.len()));
            }
            // Whoever is indoors or aboard has no place in the ranks.
            let afoot = men.iter().filter(|m| world.get::<Housed>(m.1).is_none());
            let slots: Vec<u8> = afoot.filter_map(|m| world.get::<Soldier>(m.1)).map(|s| s.slot).collect();
            if slots.windows(2).any(|w| w[0] >= w[1]) {
                out.push(format!("two men of {} share a place", id.0));
            }
            if men.iter().any(|m| world.get::<Soldier>(m.1).is_some_and(|s| s.kind != c.kind)) {
                out.push(format!("company {} is of mixed kinds", id.0));
            }
            if o.queue.len() > saladin_sim::orders::ORDER_QUEUE {
                out.push(format!("company {} has too long a queue", id.0));
            }
        }
    }
    if let Some(mut q) = world.try_query::<(&GameId, &Housed)>() {
        for (id, h) in q.iter(world) {
            if entity(world, h.host).is_none() {
                out.push(format!("{} is inside {}, which is gone", id.0, h.host));
            }
        }
    }
    if let Some(mut q) = world.try_query::<(&GameId, &Treasury)>() {
        for (id, t) in q.iter(world) {
            if t.0.0.iter().any(|&v| v < 0) {
                out.push(format!("player {} owes his treasury: {:?}", id.0, t.0));
            }
        }
    }
    let mut taken = std::collections::BTreeMap::new();
    if let Some(mut q) = world.try_query::<(&GameId, &Building)>() {
        for (id, b) in q.iter(world).filter(|(_, b)| b.state != saladin_sim::BuildState::Blueprint) {
            for t in b.tiles() {
                if let Some(other) = taken.insert(t, id.0) {
                    out.push(format!("{} and {other} are both built on {t:?}", id.0));
                }
            }
        }
    }
    out.sort();
    out
}
