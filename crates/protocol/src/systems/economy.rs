//! What the town earns, eats and feels: the season on the fields, bread and
//! taxes, who comes to live here and who leaves.

use super::work::{Dest, Town};
use super::{every, running};
use crate::*;
use saladin_sim::constants::FARM_RIPE_GRACE;
use saladin_sim::farming::{field_growth, lodge_loss};
use saladin_sim::flow::{Aim, TILE};
use saladin_sim::mood::*;
use saladin_sim::{BuildingKind, Domain, Fx, Good, Ration, Tile};

const BEAT: u64 = 40;
/// Economy ticks in a minute, over which bread and taxes are spread.
const MINUTE: u64 = 60 * TICKS_PER_SECOND / BEAT;

pub(super) fn add(schedule: &mut Schedule) {
    // Behind the whole set rather than in it, so it is ordered against the
    // supply of armies without naming it.
    schedule.add_systems(
        (grow, recover, live)
            .chain()
            .after(SimSet::Economy)
            .before(SimSet::Close)
            .run_if(running)
            .run_if(every(BEAT)),
    );
}

/// The season of every field.
fn grow(tick: Res<Tick>, hands: Query<&Settler>, mut fields: Query<(&GameId, &Building, &mut Field)>) {
    for (id, b, mut f) in &mut fields {
        if !b.standing() {
            continue;
        }
        if f.ripe {
            f.standing += 1;
            if i32::from(f.standing) > FARM_RIPE_GRACE {
                f.crop = (f.crop - lodge_loss(f.cap, tick.0 / BEAT)).max(0);
            }
            if f.crop == 0 {
                (f.ripe, f.standing) = (false, 0);
            }
            continue;
        }
        let tending = hands.iter().filter(|s| s.work == id.0 && s.errand == Errand::Working).count();
        f.crop = (f.crop + field_growth(tending as i32, f.cap, tick.0 / BEAT)).min(f.cap);
        f.ripe = f.crop == f.cap;
    }
}

/// Fish swim back and merchants forget.
fn recover(tick: Res<Tick>, mut nodes: Query<&mut Node>, mut prices: Query<&mut Prices>) {
    for mut n in &mut nodes {
        if n.regen > 0 && n.left < n.cap {
            n.left = (n.left + n.regen).min(n.cap);
        }
    }
    if tick.0.is_multiple_of(2 * BEAT) {
        for mut p in &mut prices {
            if p.0 != Default::default() {
                p.0.settle();
            }
        }
    }
}

fn live(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let map = world.resource::<Map>().clone();
    let mood_on = world.resource::<Match>().rules.has(Rules::MOOD);
    let mut realms: Vec<(u64, u8)> = world
        .query::<(&GameId, &Realm)>()
        .iter(world)
        .filter(|(_, r)| r.fallen_at.is_none())
        .map(|(id, r)| (id.0, r.team))
        .collect();
    realms.sort_unstable();
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
    for (player, team) in realms {
        let mut souls: Vec<(bool, u64)> = world
            .query::<(&GameId, &Owner, &Settler)>()
            .iter(world)
            .filter(|(_, o, _)| o.0 == player)
            .map(|(id, _, s)| (s.wait.is_some() && !s.pinned, id.0))
            .collect();
        souls.sort_unstable();
        let mut homes: Vec<(u64, Building)> = world
            .query::<(&GameId, &Owner, &Building)>()
            .iter(world)
            .filter(|(_, o, b)| o.0 == player && b.standing())
            .map(|(id, _, b)| (id.0, *b))
            .collect();
        homes.sort_unstable_by_key(|h| h.0);
        let heads = souls.len() as i32;
        let beds: i32 = homes.iter().map(|h| h.1.def().houses).sum();
        let (Some(policy), Some(mut stock)) = (get::<Policy>(world, player).copied(), get::<Treasury>(world, player).copied())
        else {
            continue;
        };
        let n = tick / BEAT;
        stock.0.add(Good::Gold, due(taxed(policy.tax, heads), n, 10 * MINUTE));
        // Bread first, then whatever can be boiled.
        let mut hungry = due(eaten(policy.ration, heads), n, MINUTE);
        for good in [Good::Food, Good::Grain, Good::Flour] {
            let eats = hungry.min(stock.0.get(good));
            stock.0.add(good, -eats);
            hungry -= eats;
        }
        let larder: i32 = [Good::Food, Good::Grain, Good::Flour].iter().map(|&g| stock.0.get(g)).sum();
        if let Some(mut t) = get_mut::<Treasury>(world, player).filter(|t| **t != stock) {
            *t = stock;
        }
        let ration = if larder == 0 && policy.ration != Ration::None && hungry > 0 { Ration::None } else { policy.ration };

        let was = get::<Mood>(world, player).map_or(MOOD_START, |m| m.0);
        let mood = if mood_on {
            let target = mood_target(ration, policy.tax, served(world, &map, &mut town, &homes, team));
            // Up slowly, down twice as fast.
            was + if target > was { i32::from(n.is_multiple_of(2)) } else { (target - was).max(-1) }
        } else {
            MOOD_START
        };
        if mood != was && let Some(mut m) = get_mut::<Mood>(world, player) {
            m.0 = mood;
        }
        if policy.alarm {
            continue;
        }
        let due = |secs: u64| tick.is_multiple_of(secs * TICKS_PER_SECOND);
        let keep = homes.iter().find(|h| h.1.kind == BuildingKind::Keep);
        if mood >= WELCOMING && heads < beds && ration != Ration::None && due(arrival_secs(mood)) {
            let Some(&(id, b)) = keep else { continue };
            let toward = Tile::new(map.size() / 2, map.size() / 2).centre();
            if let Some(door) = town.door(Dest::Piece(id, b), team, toward, tick / BEAT) {
                debug_assert!(map.point_clear(Domain::Land, door));
                setup::spawn_settler(world, player, door);
            }
        } else if mood < LEAVING
            && due(DEPARTURE_SECS)
            && heads > saladin_sim::labour::LAST_HANDS
            && let Some(&(_, id)) = souls.last()
        {
            despawn(world, id);
        }
    }
    world.insert_resource(town);
}

/// Share of houses a bakery, a shrine and a market reach.
fn served(world: &mut World, map: &Map, town: &mut Town, homes: &[(u64, Building)], team: u8) -> [Fx; 3] {
    let houses = homes.iter().filter(|h| h.1.kind == BuildingKind::House).count();
    [BuildingKind::Bakery, BuildingKind::Shrine, BuildingKind::Market].map(|kind| {
        let mut reached = 0;
        for (_, house) in homes.iter().filter(|h| h.1.kind == BuildingKind::House) {
            let mut sides = Vec::with_capacity(8);
            Dest::Piece(0, *house).goals(&mut sides);
            let near = homes.iter().filter(|h| h.1.kind == kind).any(|&(id, b)| {
                let works = get::<Workshop>(world, id).is_none_or(|w| !w.paused);
                let crow = saladin_sim::dist(b.centre(), house.centre());
                works
                    && crow <= Fx::from_num(SERVICE_REACH * 2)
                    && sides.iter().any(|&t| {
                        let aim = Aim { team, place: id, service: true };
                        town.flow
                            .cost_from(map, aim, |g| Dest::Piece(id, b).goals(g), t)
                            .is_some_and(|d| d <= SERVICE_REACH as u32 * TILE)
                    })
            });
            reached += i32::from(near);
        }
        if houses == 0 { Fx::ZERO } else { Fx::from_num(reached) / Fx::from_num(houses as i32) }
    })
}
